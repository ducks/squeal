mod advisory;
mod brin;
mod copy_export;
pub(super) mod cursors;
mod lateral_stats;
#[cfg(test)]
mod lock_timeout_tests;
mod login;
mod maintenance;
mod restore_stats;
mod sequence_projection;
mod sql_prepare;
mod temp_sequence;
mod temporary;
use super::notify;
use super::parser::Statement;
use super::sequence::call::{Call as SequenceCall, Operation as SequenceOperation};
#[cfg(test)]
mod clock_tests;
#[cfg(test)]
mod relation_identity_tests;
#[cfg(test)]
mod sequence_tests;
use super::{Catalog, Output, SqlError, engine, parser};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, OwnedMutexGuard};

pub struct Database {
    login_flag: Arc<std::sync::atomic::AtomicBool>,
    generation: u64,
    advisory: advisory::Hub,
    notifications: notify::Hub,
    catalog: Catalog,
    store: Option<crate::storage::Store>,
    failed: Option<String>,
}

impl Database {
    pub(crate) fn configure(&mut self, name: &str) -> Arc<std::sync::atomic::AtomicBool> {
        static NEXT_DB: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(16384);
        self.catalog.database_oid = if name == "postgres" {
            5
        } else {
            NEXT_DB.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        };
        self.catalog.database_name = name.to_owned();
        self.login_flag.store(
            self.catalog.login_flag(),
            std::sync::atomic::Ordering::Release,
        );
        self.login_flag.clone()
    }
    pub fn memory() -> Self {
        Self {
            catalog: Catalog::default(),
            store: None,
            failed: None,
            login_flag: Default::default(),
            generation: 0,
            advisory: Default::default(),
            notifications: Default::default(),
        }
    }
    pub fn durable(mut catalog: Catalog, store: crate::storage::Store) -> Result<Self, SqlError> {
        let recovered = catalog.clone();
        let sequences_migrated = catalog.migrate_sequences()?;
        let relations_migrated = catalog.migrate_relations()?;
        let not_null_migrated = catalog.migrate_not_null_names()?;
        let defaults_migrated = catalog.migrate_default_oids()?;
        let constraints_migrated = catalog.migrate_constraint_oids()?;
        let toast_migrated = catalog.migrate_toast()?;
        let mut database = Self {
            catalog: recovered,
            store: Some(store),
            failed: None,
            login_flag: Default::default(),
            generation: 0,
            advisory: Default::default(),
            notifications: Default::default(),
        };
        if sequences_migrated
            || relations_migrated
            || not_null_migrated
            || defaults_migrated
            || constraints_migrated
            || toast_migrated
        {
            database.publish(catalog)?;
        }
        Ok(database)
    }
    fn available(&self) -> Result<(), SqlError> {
        if self.store.as_ref().is_some_and(|store| !store.healthy()) {
            return Err(SqlError::new(
                "58030",
                "database unavailable after data-directory storage failure; restart required",
            ));
        }
        if let Some(reason) = &self.failed {
            return Err(SqlError::new(
                "58030",
                format!("database unavailable after storage failure; restart required: {reason}"),
            ));
        }
        Ok(())
    }
    fn checkpoint(&mut self) -> Result<(), SqlError> {
        self.available()?;
        if let Some(store) = &mut self.store {
            store.force_checkpoint(&self.catalog).map_err(|error| {
                SqlError::new(
                    "58030",
                    format!("checkpoint failed; restart required: {error:#}"),
                )
            })?;
        }
        Ok(())
    }

    fn publish(&mut self, working: Catalog) -> Result<(), SqlError> {
        let mut trace = crate::commit_profile::Trace::new();
        self.available()?;
        working.validate_deferred_keys()?;
        trace.mark("availability");
        if let Some(store) = &mut self.store {
            if let Err(error) = store.commit(&self.catalog, &working, &mut trace) {
                let reason = format!("{error:#}");
                self.failed = Some(reason.clone());
                return Err(SqlError::new(
                    "58030",
                    format!(
                        "storage failure; commit outcome uncertain; restart required: {reason}"
                    ),
                ));
            }
        }
        trace.mark("store_return");
        self.generation = self.generation.wrapping_add(1);
        self.login_flag
            .store(working.login_flag(), std::sync::atomic::Ordering::Release);
        self.catalog = working;
        trace.mark("publish_and_drop_previous");
        crate::fault::point("after_publish");
        trace.finish();
        Ok(())
    }

    fn publish_transaction(&mut self, mut working: Catalog) -> Result<(), SqlError> {
        working.commit_enum_additions();
        working.merge_sequence_state(&self.catalog);
        working.restarted_sequences.clear();
        working.merge_relation_allocator(&self.catalog);
        self.publish(working)
    }

    fn execute_working(
        &mut self,
        working: &mut Catalog,
        temporary: Option<&Catalog>,
        statement: Statement,
        notices: &mut Vec<crate::sql::Notice>,
        context: super::EvaluationContext,
    ) -> Result<Output, SqlError> {
        if engine::serial::needs_expansion(&statement) {
            // Reserve each generated identity before a default can bind to it.
            return engine::serial::expand(
                statement,
                working,
                context.search_path,
                |step, staged| self.execute_working(staged, temporary, step, notices, context),
            );
        }
        let partition_index = matches!(&statement,Statement::CreateIndex(_,table,_,parser::IndexKind::Ordinary{only:false,..},..) if working.partitioned(&table.name));
        let new_relation = match &statement {
            Statement::CreateView(name, ..) if !working.has_view(&name.name) => {
                Some((name.name.clone(), false))
            }
            Statement::CreateSequence(name, _) => Some((name.name.clone(), true)),
            Statement::CreateIndex(Some(name), _, _, _, _, true)
                if working.relation_name_in_use(name) =>
            {
                None
            }
            Statement::CreateIndex(name, table, columns, kind, ..) if !partition_index => Some((
                working.index_name(table, name.as_deref(), columns, kind)?,
                false,
            )),
            _ => None,
        };
        let new_hstore = matches!(&statement, Statement::CreateExtension(name,_,_) if name=="hstore")
            && working.enum_types().hstore.is_none();
        let new_vector = matches!(&statement, Statement::CreateExtension(name,_,_) if name=="vector")
            && working.enum_types().vector.installation().is_none();
        let new_unaccent = matches!(&statement, Statement::CreateExtension(name,_,_) if name=="unaccent")
            && working.enum_types().unaccent.is_none();
        let new_trigram = matches!(&statement, Statement::CreateExtension(name,_,_) if name=="pg_trgm")
            && working.enum_types().pg_trgm.is_none();
        let new_user_type = match &statement {
            Statement::CreateEnum(name, labels) => Some((name.name.clone(), 1 + labels.len())),
            Statement::CreateRange(name, spec) => Some((
                name.name.clone(),
                1 + 2 * usize::from(spec.definition.has_companion()),
            )),
            _ => None,
        };
        // A routine may allocate table row types before its own OID.
        // Reserve that complete range together, including OUT-only types.
        let composite_routine = match &statement {
            Statement::CreateFunction(_, body, _) => body.sql.as_ref().is_some_and(|sig| {
                sig.args
                    .iter()
                    .map(|arg| arg.1)
                    .chain(sig.outputs.iter().map(|out| out.ty))
                    .chain(std::iter::once(sig.result))
                    .any(|ty| matches!(ty, super::types::Type::Composite(_)))
            }),
            _ => false,
        };
        let new_function =
            if !composite_routine && let Statement::CreateFunction(name, body, _) = &statement {
                let schema = working.function_schema(name, context.search_path)?;
                working
                    .function_oid(&schema, &name.name, &body.types())
                    .is_none()
                    .then(|| (schema, name.name.clone(), body.types()))
            } else {
                None
            };
        let existing_enum = match &statement {
            Statement::AddEnumValue(change) => working
                .enum_types()
                .resolve(Some("public"), &change.name.name),
            _ => None,
        };
        // Reserve all identities for a multi-object DDL statement together across rollback.
        let reserve_ids = composite_routine
            || partition_index
            || matches!(&statement,Statement::CreateExtension(n,_,_) if n=="btree_gin")
            || matches!(
                statement,
                Statement::CastDdl(_)
                    | Statement::LoginEvent(super::parser::login::Command::Create(..), _)
                    | Statement::Statistics(..)
                    | Statement::CreateHashClass(..)
                    | Statement::Administration(
                        super::parser::Administration::CreateDomain(..)
                            | super::parser::Administration::Schema(_)
                            | super::parser::Administration::Operator(_)
                            | super::parser::Administration::Comparison(_, Some(_))
                            | super::parser::Administration::CreateRole { .. },
                        _
                    )
                    | Statement::AddEnumValue(_)
                    | Statement::Create(..)
                    | Statement::Materialized(..)
                    | Statement::CreateAs(..)
                    | Statement::NullConstraint(..)
                    | Statement::SetPersistence(..)
                    | Statement::ClusterMark(..)
                    | Statement::ReplicaIdentity(..)
                    | Statement::AlterNotNull(..)
                    | Statement::AddKey(..)
                    | Statement::AddPrimaryKey(..)
                    | Statement::AddCheck(..)
                    | Statement::AddForeignKey(..)
                    | Statement::ChangeColumn(..)
            )
            || matches!(
                &statement,
                Statement::Administration(super::parser::Administration::RoleCommand(cmd), _)
                    if matches!(cmd.as_ref(), super::parser::RoleCommand::AddColumn(..))
            );
        if reserve_ids {
            working.merge_relation_allocator(&self.catalog);
        }
        // Keep shared writes and ownership checks on the staged catalog.
        // Only the SELECT source sees the additional session catalog rows.
        let source = if matches!(statement, Statement::CreateAs(..)) {
            temporary.map(|local| working.with_temporary_classes(local))
        } else {
            None
        };
        let objects = super::large_object::Frame::new(&working.objects);
        let output = engine::execute_using(
            statement,
            working,
            super::EvaluationContext {
                objects: Some(&objects),
                ..context
            },
            notices,
            source.as_ref(),
        )?;
        if let Some(updated) = objects.changes() {
            working.set_objects(updated);
        }
        if let Some(oid) = existing_enum {
            working.mark_enum_additions(oid, &self.catalog);
        }
        if reserve_ids {
            let mut reserved = self.catalog.clone();
            reserved.merge_relation_allocator(working);
            self.publish(reserved)?;
        }
        if let Some((schema, name, types)) = new_function {
            let mut reserved = self.catalog.clone();
            let oid = reserved.reserve_relation_oid()?;
            self.publish(reserved)?;
            working.remap_function(&schema, &name, &types, oid)?;
        }
        if new_vector {
            let mut reserved = self.catalog.clone();
            let ids = (0..super::vector_catalog::ID_COUNT)
                .map(|_| reserved.reserve_relation_oid())
                .collect::<Result<Vec<_>, _>>()?;
            self.publish(reserved)?;
            working.remap_vector(&ids)?;
        }
        if new_unaccent {
            let mut reserved = self.catalog.clone();
            let ids = (0..super::extensions::UNACCENT_FUNCTIONS.len() + 1)
                .map(|_| reserved.reserve_relation_oid())
                .collect::<Result<Vec<_>, _>>()?;
            self.publish(reserved)?;
            working.remap_unaccent(&ids)?;
        }
        if new_trigram {
            let mut reserved = self.catalog.clone();
            let ids = (0..super::extensions::TRIGRAM_FUNCTIONS.len() + 1)
                .map(|_| reserved.reserve_relation_oid())
                .collect::<Result<Vec<_>, _>>()?;
            self.publish(reserved)?;
            working.remap_trigram(&ids)?;
        }
        if new_hstore {
            let mut reserved = self.catalog.clone();
            let ids = (0..super::extensions::HSTORE_FUNCTIONS.len() + 2)
                .map(|_| reserved.reserve_relation_oid())
                .collect::<Result<Vec<_>, _>>()?;
            self.publish(reserved)?;
            working.remap_hstore(&ids)?;
        }
        if let Some((name, extra)) = new_user_type {
            let mut reserved = self.catalog.clone();
            let oid = reserved.reserve_relation_oid()?;
            for _ in 0..extra {
                reserved.reserve_relation_oid()?;
            }
            self.publish(reserved)?;
            working.remap_user_type_oid(&name, oid)?;
        }
        if let Some((name, sequence)) = new_relation {
            let mut reserved = self.catalog.clone();
            let oid = reserved.reserve_relation_oid()?;
            let sequence_id = sequence
                .then(|| reserved.reserve_sequence_id())
                .transpose()?;
            self.publish(reserved)?;
            working.remap_relation_oid(&name, oid)?;
            if let Some(id) = sequence_id {
                working.remap_sequence_id(&name, id)?;
            }
        }
        Ok(output)
    }
}

struct Savepoint {
    held: advisory::Held,
    relations: std::collections::BTreeSet<(u32, &'static str)>,
    large_mark: u64,
    cursor_mark: u64,
    notification_count: usize,
    temporary: Option<Box<Catalog>>,
    name: String,
    working: Catalog,
    dirty: bool,
    settings: super::settings_state::SettingsState,
}

type ReadLocks = std::collections::BTreeSet<(u32, Option<(u32, u16)>)>;
struct Transaction {
    isolation: parser::Isolation,
    reads: Option<ReadLocks>,
    identity: super::txid::Transaction,
    held: advisory::Held,
    relations: std::collections::BTreeSet<(u32, &'static str)>,
    cursors: cursors::Cursors,
    notifications: Vec<notify::Command>,
    temporary: Option<Box<Catalog>>,
    points: Vec<Savepoint>,
    failed: bool,
    started_at: super::clock::MessageTime,
    committed: OwnedMutexGuard<Database>,
    working: Catalog,
    dirty: bool,
    executed: bool,
    accessed_temp: bool,
}

impl Transaction {
    // The transaction guard excludes concurrent changes. Record each mode
    // once per relation for pg_locks and savepoint rollback.
    fn lock_relations(&mut self, oids: impl IntoIterator<Item = u32>, mode: &'static str) {
        self.relations.extend(oids.into_iter().map(|id| (id, mode)));
    }

    fn commit(mut self, endpoint: &notify::Endpoint) -> Result<Option<Box<Catalog>>, SqlError> {
        let mut db = self.committed;
        db.available()?;
        if let Some(temp) = &mut self.temporary {
            temp.finish_temporary()?;
        }
        let pending = if self.notifications.is_empty() {
            None
        } else {
            Some(db.notifications.prepare(endpoint, self.notifications)?)
        };
        if self.dirty {
            if self.identity.read_only {
                return Err(read_only_error("write"));
            }
            db.publish_transaction(self.working)?;
        }
        if let Some(delivery) = pending {
            db.notifications.publish(endpoint, delivery);
        }
        self.identity.complete(true);
        Ok(self.temporary)
    }
}

type SequenceChanges = BTreeMap<u64, super::sequence::State>;

fn publish_sequences(db: &mut Database, changes: SequenceChanges) -> Result<(), SqlError> {
    if changes.is_empty() {
        return Ok(());
    }
    let mut published = db.catalog.clone();
    for (id, state) in changes {
        published.set_sequence_state(id, state)?;
    }
    db.publish(published)
}

fn mutate_sequence(
    committed: &mut Database,
    working: &mut Catalog,
    session: (&mut BTreeMap<u64, i64>, &mut Option<u64>),
    points: &mut [Savepoint],
    id: u64,
    setting: Option<(i64, bool)>,
    changes: Option<&mut SequenceChanges>,
) -> Result<i64, SqlError> {
    committed.available()?;
    let (currvals, last) = session;
    let (name, definition, provisional) = working.sequence(id).ok_or_else(|| {
        SqlError::new(
            "0A000",
            "prepared sequence target no longer exists; prepare the statement again",
        )
    })?;
    let name = name.to_owned();
    let definition = definition.clone();
    let update_currval = setting.is_none_or(|(_, called)| called);
    if update_currval && !currvals.contains_key(&id) && currvals.len() >= 1024 {
        return Err(SqlError::new(
            "54000",
            "session sequence cache limit exceeded",
        ));
    }
    let committed_state = if working.restarted_sequences.contains_key(&id) {
        None
    } else {
        changes
            .as_ref()
            .and_then(|map| map.get(&id).copied())
            .or_else(|| committed.catalog.sequence(id).map(|(_, _, state)| state))
    };
    let state = if let Some((value, called)) = setting {
        definition.set(&name, value, called)?
    } else {
        definition.next(&name, committed_state.unwrap_or(provisional))?
    };
    if committed_state.is_some() {
        if let Some(changes) = changes {
            changes.insert(id, state);
        } else {
            let mut published = committed.catalog.clone();
            published.set_sequence_state(id, state)?;
            committed.publish(published)?;
        }
    }
    working.set_sequence_state(id, state)?;
    // A savepoint after the same restart sees subsequent nextval/setval calls.
    // Earlier savepoints refer to a different sequence state.
    if let Some(version) = working.restarted_sequences.get(&id) {
        for point in points.iter_mut().rev() {
            if point.working.restarted_sequences.get(&id) != Some(version) {
                break;
            }
            point.working.set_sequence_state(id, state)?;
        }
    }
    if update_currval {
        currvals.insert(id, state.last_value);
    }
    if setting.is_none() {
        *last = Some(id);
    }
    Ok(state.last_value)
}

enum Ownership {
    Idle,
    Implicit(Transaction),
    Explicit(Transaction),
    FailedExplicit,
}

pub struct SyncOutcome {
    pub status: u8,
    pub transaction_ended: bool,
}

pub struct Session {
    pub(crate) file_roots: Arc<crate::copy_directory::Directories>,
    random: Arc<super::random_stream::Stream>,
    held_cursors: cursors::Cursors,
    prepared: BTreeMap<String, sql_prepare::Entry>,
    lock_owner: Arc<()>,
    pub(crate) user: String,
    pub(crate) endpoint: notify::Endpoint,
    temporary: Option<Box<Catalog>>,
    statement_deadline: Option<tokio::time::Instant>,
    message_time: Option<super::clock::MessageTime>,
    failed_transaction_time: Option<super::clock::MessageTime>,
    catalog: Arc<Mutex<Database>>,
    ownership: Ownership,
    transaction_ended: bool,
    snapshot_leases: Vec<std::sync::Weak<engine::SnapshotData>>,
    settings: super::settings_state::SettingsState,
    sequence_currvals: BTreeMap<u64, i64>,
    sequence_last: Option<u64>,
    simple_batch: bool,
    batch_legacy: bool,
    notices: Vec<crate::sql::Notice>,
}

pub(super) fn read_only_error(name: &str) -> SqlError {
    SqlError::new(
        "25006",
        format!("cannot execute {name} in a read-only transaction"),
    )
}
impl Session {
    fn read_only(&self) -> bool {
        matches!(&self.ownership,Ownership::Explicit(tx) if tx.identity.read_only)
    }
    fn execute_sequence_call(&mut self, call: &SequenceCall) -> Result<Output, SqlError> {
        let tx = match &mut self.ownership {
            Ownership::Implicit(tx) | Ownership::Explicit(tx) => tx,
            _ => {
                return Err(SqlError::new(
                    "XX000",
                    "sequence call has no catalog ownership",
                ));
            }
        };
        tx.committed.available()?;
        let identity = if call.operation == SequenceOperation::Last {
            self.sequence_last
        } else {
            call.identity
        };
        if let Some(id) = identity
            && tx
                .temporary
                .as_deref()
                .is_some_and(|c| c.sequence(id).is_some())
        {
            return self.execute_local_sequence(call, id);
        }
        call.validate(&tx.working)?;
        let value = if call.null {
            super::Value::Null
        } else {
            let id = if call.operation == SequenceOperation::Last {
                self.sequence_last
                    .filter(|id| tx.working.sequence(*id).is_some())
                    .ok_or_else(|| {
                        SqlError::new("55000", "lastval is not yet defined in this session")
                    })?
            } else {
                call.identity
                    .ok_or_else(|| SqlError::new("XX000", "sequence call has no identity"))?
            };
            let (name, _, _) = tx.working.sequence(id).ok_or_else(|| {
                SqlError::new(
                    "0A000",
                    "prepared sequence target no longer exists; prepare the statement again",
                )
            })?;
            let name = name.to_owned();
            match call.operation {
                SequenceOperation::Current | SequenceOperation::Last => {
                    super::Value::Integer(*self.sequence_currvals.get(&id).ok_or_else(|| {
                        SqlError::new(
                            "55000",
                            format!(
                                "currval of sequence \"{name}\" is not yet defined in this session"
                            ),
                        )
                    })?)
                }
                SequenceOperation::Next | SequenceOperation::Set => {
                    if tx.identity.read_only {
                        return Err(read_only_error(
                            if call.operation == SequenceOperation::Set {
                                "setval()"
                            } else {
                                "nextval()"
                            },
                        ));
                    }
                    let setting = if call.operation == SequenceOperation::Set {
                        Some((
                            call.value
                                .ok_or_else(|| SqlError::new("XX000", "setval has no value"))?,
                            call.called,
                        ))
                    } else {
                        None
                    };
                    super::Value::Integer(mutate_sequence(
                        &mut tx.committed,
                        &mut tx.working,
                        (&mut self.sequence_currvals, &mut self.sequence_last),
                        &mut tx.points,
                        id,
                        setting,
                        None,
                    )?)
                }
            }
        };
        tx.executed = true;
        Ok(Output {
            is_query: true,
            relations: Default::default(),
            columns: call.columns(),
            rows: vec![vec![value]],
            tag: "SELECT 1".into(),
        })
    }

    pub(crate) fn legacy_strings(&self) -> bool {
        if self.simple_batch {
            self.batch_legacy
        } else {
            self.settings.legacy_strings()
        }
    }

    async fn parse_statement(&mut self, sql: &str, legacy: bool) -> Result<Statement, SqlError> {
        let (mut statement, warnings) = self.parse_unscoped(sql, legacy).await?;
        self.notices.extend(warnings.into_iter().filter_map(|w| {
            if w.code == "00000" {
                self.settings.allows_notice().then_some(w)
            } else {
                self.settings.warning(w)
            }
        }));
        let path = self.settings.search_path();
        if let Statement::Administration(parser::Administration::Schema(cmd), _) = &mut statement {
            if let parser::SchemaCommand::Elements { path: outer, .. } = cmd.as_mut() {
                *outer = path.to_owned();
            }
        }
        // Pin session-local sources before resolving the persistent search path.
        if let Statement::Create(_, _, _, options) = &mut statement {
            for clause in &mut options.like {
                if path != "public, pg_temp" && self.is_temporary(&clause.source) {
                    clause.source.schema = Some("pg_temp".into());
                }
            }
        }
        let named = !matches!(path, "" | "\"\"" | "public" | "\"$user\", public");
        let catalog_name = matches!(&statement, Statement::Create(n,..) if super::regclass::catalog_oid(&n.name).is_some());
        if (named || sql.contains('.') || catalog_name)
            && !matches!(
                statement,
                Statement::Begin(..)
                    | Statement::PrepareTransaction
                    | Statement::Commit
                    | Statement::Rollback
                    | Statement::RollbackTo(_)
                    | Statement::Setting(_)
                    | Statement::Empty
            )
        {
            match &self.ownership {
                Ownership::Implicit(tx) | Ownership::Explicit(tx) => {
                    tx.working.scope_statement(&mut statement, path)?
                }
                Ownership::Idle => self
                    .lock()
                    .await?
                    .catalog
                    .scope_statement(&mut statement, path)?,
                Ownership::FailedExplicit => {}
            }
        }
        Ok(statement)
    }
    async fn parse_unscoped(
        &mut self,
        sql: &str,
        legacy: bool,
    ) -> Result<(Statement, Vec<SqlError>), SqlError> {
        let path = self.evaluation_context().search_path;
        // Never leak a session type identity into persistent DDL. Resolve
        // direct scalar casts in the private catalog before shared lookup.
        if self.settings.search_path() != "public, pg_temp"
            && let Some(local) = self.local_catalog()
            && !local.enum_types().definitions.is_empty()
            && let Ok((Statement::Select(query), warnings)) =
                parser::parse_with_warnings(sql, Some(local.enum_types()), path, legacy)
            && query.sources.is_empty()
            && query.memberships.is_empty()
            && query.unions.is_empty()
            && matches!(query.items.as_slice(), [parser::Item::Expr(parser::Expr{kind:parser::ExprKind::Cast(_, super::Type::Domain(d), ..), ..},_)] if local.enum_types().domain(d.oid() as u32)==Some(*d))
        {
            return Ok((Statement::Select(query), warnings));
        }
        if self.evaluation_context().role_oid.is_some() && sql.contains('.') {
            let registry = self.parser_registry(sql.contains('%')).await?;
            return parser::parse_with_warnings(sql, Some(&registry), path, legacy);
        }
        if let Ok(statement) = parser::parse_with_warnings(sql, None, path, legacy) {
            // Resolve typed table dependencies before accepting type or column changes.
            if !matches!(
                statement.0,
                Statement::ConditionalDrop(..)
                    | Statement::ChangeEnum(_, parser::EnumChange::Drop)
                    | Statement::ChangeColumn(..)
            ) {
                return Ok(statement);
            }
        }
        let registry = self.parser_registry(sql.contains('%')).await?;

        parser::parse_with_warnings(sql, Some(&registry), path, legacy)
    }
    pub async fn enum_registry(&mut self) -> Result<super::enums::Registry, SqlError> {
        self.parser_registry(false).await
    }
    async fn parser_registry(&mut self, columns: bool) -> Result<super::enums::Registry, SqlError> {
        let role = self.evaluation_context().role_oid;
        let mut registry = match &self.ownership {
            Ownership::Implicit(tx) | Ownership::Explicit(tx) => {
                tx.committed.available()?;
                tx.working.parser_types(role, columns)?
            }
            Ownership::FailedExplicit => return Ok(Default::default()),
            Ownership::Idle => self.lock().await?.catalog.parser_types(role, columns)?,
        };
        if columns
            && role.is_none_or(|id| id == 10)
            && let Some(local) = self.local_catalog()
        {
            local.result_columns(&mut registry);
        }
        Ok(registry)
    }
    pub async fn relation_names(&mut self) -> Result<super::regclass::RelationNames, SqlError> {
        match &self.ownership {
            Ownership::Implicit(tx) | Ownership::Explicit(tx) => {
                tx.committed.available()?;
                Ok(tx.working.relation_names())
            }
            Ownership::FailedExplicit => Err(Self::aborted()),
            Ownership::Idle => Ok(self.lock().await?.catalog.relation_names()),
        }
    }

    pub fn evaluation_context(&self) -> super::types::EvaluationContext<'static> {
        let mut context = self.settings.evaluation_context();
        if let Ownership::Implicit(tx) | Ownership::Explicit(tx) = &self.ownership {
            context.isolation = tx.isolation;
        }
        context.backend_pid = self.endpoint.id;
        context.temp_namespace = self
            .local_catalog()
            .and_then(Catalog::temp_namespace)
            .unwrap_or_default();
        context.statement_deadline = self.statement_deadline;
        context.statement_timestamp = self.message_time.map(super::clock::MessageTime::micros);
        context.transaction_timestamp = match &self.ownership {
            Ownership::Implicit(tx) | Ownership::Explicit(tx) => Some(tx.started_at.micros()),
            Ownership::Idle => None,
            Ownership::FailedExplicit => self
                .failed_transaction_time
                .map(super::clock::MessageTime::micros),
        };
        context
    }

    // The protocol supplies one epoch per complete Q/P/B/E/D message. A later
    // message changes statement time without changing an existing transaction.
    pub fn start_message(&mut self, time: super::clock::MessageTime) {
        self.message_time = Some(time);
        self.arm_statement();
    }

    fn arm_statement(&mut self) {
        let millis = self.settings.statement_timeout_millis();
        if millis != 0 && self.statement_deadline.is_none() {
            self.statement_deadline =
                Some(tokio::time::Instant::now() + Duration::from_millis(u64::from(millis)));
        }
    }

    pub(crate) fn finish_statement(&mut self) {
        self.statement_deadline = None;
    }

    pub(crate) fn check_statement_timeout(&self) -> Result<(), SqlError> {
        super::types::check_deadline(self.statement_deadline)
    }

    fn command_context(&self) -> super::types::EvaluationContext<'static> {
        let mut context = self.evaluation_context();
        if matches!(self.ownership, Ownership::Idle) {
            // Simple idle execution does not retain a Transaction object.
            context.transaction_timestamp = context.statement_timestamp;
        }
        context
    }
    pub async fn bind_snapshot(
        &mut self,
        statement: &super::PreparedStatement,
        budget: usize,
    ) -> Result<Option<super::SelectSnapshot>, SqlError> {
        if !matches!(statement.plan, super::prepared::Plan::Select { .. }) {
            return Ok(None);
        }
        let snapshot = self
            .prepare_extended(|catalog| statement.bind_snapshot(catalog, budget))
            .await?;
        self.snapshot_leases
            .retain(|lease| lease.strong_count() > 0);
        if let Some(snapshot) = &snapshot {
            self.snapshot_leases.push(snapshot.lease());
        }
        Ok(snapshot)
    }

    pub async fn revalidate_statement(
        &mut self,
        statement: &super::PreparedStatement,
    ) -> Result<(), SqlError> {
        self.prepare_extended(|catalog| statement.revalidate(catalog))
            .await
    }

    pub fn take_transaction_ended(&mut self) -> bool {
        std::mem::take(&mut self.transaction_ended)
    }

    pub async fn prepare_statement(
        &mut self,
        sql: &str,
        initial_types: &[super::Type],
    ) -> Result<super::PreparedStatement, SqlError> {
        let legacy = self.legacy_strings();
        if legacy && self.settings.warn_escapes() && sql.contains('\\') {
            parser::scan_legacy(sql, &mut self.notices)?;
        }
        self.prepare_in_mode(sql, initial_types, legacy).await
    }

    pub(crate) async fn prepare_in_mode(
        &mut self,
        sql: &str,
        initial_types: &[super::Type],
        legacy: bool,
    ) -> Result<super::PreparedStatement, SqlError> {
        let result = async {
            let mut statement = self.parse_statement(sql, legacy).await?;
            if matches!(
                statement,
                Statement::Commit
                    | Statement::PrepareTransaction
                    | Statement::Rollback
                    | Statement::RollbackTo(_)
            ) || (matches!(statement, Statement::Empty)
                && matches!(self.ownership, Ownership::FailedExplicit))
            {
                return super::PreparedStatement::utility(statement, initial_types);
            }
            if self.uses_temporary(&mut statement)? {
                return Err(temporary::unsupported());
            }
            let binding = self.evaluation_context().into();
            self.prepare_extended(|catalog| {
                super::PreparedStatement::prepare_with_context(
                    statement,
                    catalog,
                    initial_types,
                    binding,
                )
            })
            .await
        }
        .await;
        if result.is_err() {
            self.extended_error();
        }
        result
    }

    #[cfg(test)]
    pub async fn execute_prepared(
        &mut self,
        statement: &super::PreparedStatement,
        values: &[super::Value],
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        self.execute_bound(statement, values, None).await
    }

    async fn execute_session_call(
        &mut self,
        call: &super::session_call::Call,
        values: &[super::Value],
    ) -> Result<Output, SqlError> {
        use super::Value;
        use super::session_call::Kind;
        let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership else {
            return Err(SqlError::new("XX000", "session call has no transaction"));
        };
        tx.executed = true;
        let value = match call.kind {
            Kind::SetConfig => return self.settings.set_config(call, values),
            Kind::Sleep => call.sleep(values, self.statement_deadline).await?,
            Kind::Notify => {
                call.notify(values)?.stage(&mut tx.notifications)?;
                Value::Text(String::new())
            }
            Kind::Usage => Value::Float8(super::float8::Float8::new(
                tx.committed.notifications.usage(),
            )),
        };
        Ok(Output {
            is_query: true,
            relations: Default::default(),
            columns: call.columns(),
            rows: vec![vec![value]],
            tag: "SELECT 1".into(),
        })
    }

    pub async fn execute_bound(
        &mut self,
        statement: &super::PreparedStatement,
        values: &[super::Value],
        snapshot: Option<&super::SelectSnapshot>,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        let (output, notice, failure) = self
            .execute_bound_partial(statement, values, snapshot, None)
            .await?;
        match failure {
            Some(error) => Err(error),
            None => Ok((output, notice)),
        }
    }

    pub async fn execute_bound_partial(
        &mut self,
        statement: &super::PreparedStatement,
        values: &[super::Value],
        snapshot: Option<&super::SelectSnapshot>,
        active_portal: Option<&str>,
    ) -> Result<(Output, Option<SqlError>, Option<SqlError>), SqlError> {
        let mut failure = None;
        let result = async {
            statement.validate_parameters(values)?;
            if !matches!(statement.plan, super::prepared::Plan::Utility(_))
                && self.switched_role().is_some()
            {
                return Err(temporary::outside_role_scope());
            }
            match &statement.plan {
                super::prepared::Plan::Utility(syntax) => {
                    if !matches!(
                        syntax,
                        Statement::Commit
                            | Statement::PrepareTransaction
                            | Statement::Rollback
                            | Statement::RollbackTo(_)
                    ) {
                        self.start_extended_command().await?;
                    }
                    self.execute_statement(syntax.clone()).await
                }
                super::prepared::Plan::Mutation(plan) => {
                    if self.read_only() {
                        return Err(read_only_error("modification"));
                    }
                    self.start_extended_command().await?;
                    let context = self.command_context();
                    let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership
                    else {
                        unreachable!("successful extended start owns a catalog")
                    };
                    let result = plan.execute(
                        &mut tx.working,
                        values,
                        super::EvaluationContext {
                            txid: Some(&tx.identity),
                            ..context
                        },
                    );
                    let messages = tx.identity.take_notices();
                    if self.settings.allows_notice() {
                        self.notices.extend(messages);
                    }
                    let output = result?;
                    context.check_timeout()?;
                    tx.dirty = true;
                    tx.executed = true;
                    Ok((output, None))
                }
                super::prepared::Plan::Insert(plan) => self
                    .execute_prepared_insert(plan.clone(), values)
                    .await
                    .map(|output| (output, None)),
                super::prepared::Plan::SessionCall(call) => {
                    self.start_extended_command().await?;
                    self.execute_session_call(call, values)
                        .await
                        .map(|output| (output, None))
                }
                super::prepared::Plan::SequenceCall(call) => {
                    self.start_extended_command().await?;
                    self.execute_sequence_call(call)
                        .map(|output| (output, None))
                }
                super::prepared::Plan::Select { .. } => {
                    self.start_extended_command().await?;
                    let context = self.command_context();
                    match &mut self.ownership {
                        Ownership::Implicit(tx) | Ownership::Explicit(tx) => {
                            let relations = tx.working.relation_names();
                            if tx.dirty {
                                tx.identity.assign();
                            }
                            let frame =
                                cursors::Frame::new(&tx.working, &tx.cursors, active_portal);
                            let context = super::EvaluationContext {
                                txid: Some(&tx.identity),
                                portals: Some(&frame),
                                ..context
                            };
                            let result = statement
                                .execute_select_partial(
                                    snapshot.map_or(&tx.working, |snapshot| snapshot.catalog()),
                                    values,
                                    context.with_relations(&relations),
                                )
                                .inspect(|_| tx.executed = true)
                                .map(|(output, error)| {
                                    failure = error;
                                    (output, None)
                                });
                            if result.is_ok() && failure.is_none() {
                                frame.finish(&mut tx.cursors)?;
                            }
                            let messages = tx.identity.take_notices();
                            if self.settings.allows_notice() {
                                self.notices.extend(messages);
                            }
                            result
                        }
                        _ => Err(SqlError::new(
                            "XX000",
                            "extended SELECT has no catalog ownership",
                        )),
                    }
                }
            }
        }
        .await;
        if result.is_err() || failure.is_some() {
            self.extended_error();
        }
        result.map(|(output, notice)| (output, notice, failure))
    }

    #[cfg(test)]
    pub fn new(catalog: Arc<Mutex<Database>>) -> Self {
        Self::with_settings(catalog, super::Settings::default())
    }

    pub fn with_settings(catalog: Arc<Mutex<Database>>, defaults: super::Settings) -> Self {
        Self {
            file_roots: Default::default(),
            lock_owner: Default::default(),
            random: Default::default(),
            user: "postgres".into(),
            temporary: None,
            statement_deadline: None,
            message_time: None,
            failed_transaction_time: None,
            catalog,
            ownership: Ownership::Idle,
            transaction_ended: false,
            snapshot_leases: Vec::new(),
            prepared: Default::default(),
            settings: super::settings_state::SettingsState::new(defaults),
            sequence_currvals: BTreeMap::new(),
            sequence_last: None,
            held_cursors: Default::default(),
            simple_batch: false,
            batch_legacy: false,
            notices: Vec::new(),
            endpoint: Default::default(),
        }
    }

    pub fn client_encoding(&self) -> &'static str {
        self.settings.client_encoding()
    }

    pub fn parameter_status_changes(&mut self) -> Vec<(String, String)> {
        self.settings.changes()
    }

    pub fn idle_transaction_timeout_millis(&self) -> u32 {
        if self.status() == b'I' {
            0
        } else {
            self.settings.idle_transaction_timeout_millis()
        }
    }

    pub fn status(&self) -> u8 {
        match self.ownership {
            Ownership::Idle => b'I',
            Ownership::Explicit(ref tx) if tx.failed => b'E',
            Ownership::FailedExplicit => b'E',
            Ownership::Implicit(_) | Ownership::Explicit(_) => b'T',
        }
    }

    pub(crate) fn simple_statements<'a>(
        &mut self,
        sql: &'a str,
    ) -> Result<Vec<(usize, &'a str)>, SqlError> {
        if matches!(self.ownership, Ownership::Implicit(_)) {
            return Err(Self::unsynchronized_query());
        }
        // All commands in a single Query message share its original lexical
        // mode, even across SET, RESET or transaction boundaries.
        self.batch_legacy = self.settings.legacy_strings();
        let path = self.evaluation_context().search_path;
        let warn = self.batch_legacy && self.settings.warn_escapes() && sql.contains('\\');
        let statements = parser::simple_statements(
            sql,
            path,
            self.batch_legacy,
            warn.then_some(&mut self.notices),
        )?;
        self.simple_batch = statements.len() > 1;
        Ok(statements)
    }

    pub(crate) fn in_batch(&self) -> bool {
        self.simple_batch
    }

    pub(crate) async fn begin_simple_command(&mut self) -> Result<(), SqlError> {
        self.arm_statement();
        // A transaction exit in the middle starts a new implicit group.
        if self.simple_batch && matches!(self.ownership, Ownership::Idle) {
            self.start_extended_command().await?;
        }
        Ok(())
    }

    pub(crate) async fn finish_batch(&mut self) -> Result<(), SqlError> {
        self.simple_batch = false;
        self.sync().await.map(drop)
    }

    pub(crate) async fn sync_copy(&mut self) -> Result<(), SqlError> {
        if !self.simple_batch {
            self.sync().await?;
        }
        Ok(())
    }

    fn unsynchronized_query() -> SqlError {
        SqlError::new(
            "0A000",
            "simple Query during an unsynchronized extended cycle is not supported",
        )
    }

    pub fn fail(&mut self) {
        self.simple_batch = false;
        self.extended_error();
    }

    pub fn extended_error(&mut self) {
        if let Ownership::Explicit(tx) = &mut self.ownership {
            if !tx.points.is_empty() {
                tx.failed = true;
                return;
            }
        }
        self.settings.finish(false);
        let mut previous = std::mem::replace(&mut self.ownership, Ownership::Idle);
        if let Ownership::Explicit(tx) | Ownership::Implicit(tx) = &mut previous {
            self.held_cursors = std::mem::take(&mut tx.cursors);
            self.held_cursors.finish(false);
        }
        self.failed_transaction_time = match &previous {
            Ownership::Explicit(tx) => Some(tx.started_at),
            Ownership::FailedExplicit => self.failed_transaction_time,
            Ownership::Idle | Ownership::Implicit(_) => None,
        };
        self.ownership = match previous {
            Ownership::Explicit(_) | Ownership::FailedExplicit => Ownership::FailedExplicit,
            Ownership::Implicit(_) | Ownership::Idle => Ownership::Idle,
        };
        self.transaction_ended = true;
        self.snapshot_leases.clear();
    }

    async fn lock(&self) -> Result<OwnedMutexGuard<Database>, SqlError> {
        let wait = self.catalog.clone().lock_owned();
        let millis = self.settings.lock_timeout_millis();
        self.check_statement_timeout()?;
        let lock_deadline = (millis != 0)
            .then(|| tokio::time::Instant::now() + Duration::from_millis(u64::from(millis)));
        let first = self
            .statement_deadline
            .into_iter()
            .chain(lock_deadline)
            .min();
        let mut guard = if let Some(deadline) = first {
            tokio::time::timeout_at(deadline, wait).await.map_err(|_| {
                if self.statement_deadline == Some(deadline) {
                    SqlError::statement_timeout()
                } else {
                    SqlError::new("55P03", "canceling statement due to lock timeout")
                }
            })?
        } else {
            wait.await
        };
        self.check_statement_timeout()?;
        guard.available()?;
        guard.catalog.bootstrap_user(&self.user);
        Ok(guard)
    }

    fn aborted() -> SqlError {
        SqlError::new(
            "25P02",
            "current transaction is aborted, commands ignored until end of transaction block",
        )
    }

    fn start_implicit(
        &mut self,
        committed: OwnedMutexGuard<Database>,
        started_at: super::clock::MessageTime,
    ) {
        let working = committed.catalog.clone();
        self.settings.begin();
        self.ownership = Ownership::Implicit(Transaction {
            isolation: parser::Isolation::default(),
            reads: None,
            identity: super::txid::Transaction::for_session(&self.random, &self.file_roots),
            held: Default::default(),
            relations: Default::default(),
            notifications: Vec::new(),
            cursors: std::mem::take(&mut self.held_cursors),
            temporary: self.temporary.clone(),
            started_at,
            committed,
            working,
            dirty: false,
            points: Vec::new(),
            failed: false,
            executed: false,
            accessed_temp: false,
        });
    }

    async fn execute_table_call(
        &mut self,
        mut call: TableCall,
        idle: bool,
        failure: &mut Option<SqlError>,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        for command in call.commands {
            let is_return = matches!(command, Statement::Select(_));
            let result = Box::pin(self.execute_statement(command)).await;
            if let Ok((out, _)) = &result
                && is_return
            {
                let [column] = out.columns.as_slice() else {
                    return Err(SqlError::new("42601", "expected one RETURN column"));
                };
                if let Some(format) = &call.notice_loop {
                    if column.ty != super::Type::Int4 {
                        return Err(SqlError::new("42804", "expected integer loop input"));
                    }
                    if self.settings.allows_notice() {
                        for row in &out.rows {
                            self.command_context().check_timeout()?;
                            let value = match row.first() {
                                Some(super::Value::Integer(n)) => n.to_string(),
                                _ => "<NULL>".to_owned(),
                            };
                            self.notices
                                .push(SqlError::new("00000", format.replacen('%', &value, 1)));
                        }
                    }
                    continue;
                }
                let value = out
                    .rows
                    .first()
                    .and_then(|r| r.first())
                    .cloned()
                    .unwrap_or(super::Value::Null);
                call.value = super::types::cast_context(
                    value,
                    column.ty,
                    call.ty,
                    false,
                    self.command_context(),
                )?;
            }
            if let Err(error) = result {
                *failure = Some(match &call.ddl {
                    Some(block) => block.with_context(error),
                    None => error,
                });
                return Ok((command_result(call.label, call.ty, None), None));
            }
        }
        let output = command_result(call.label, call.ty, Some(call.value));
        if idle {
            super::encoding::check_output(&output, self.client_encoding(), self.command_context())?;
            self.sync().await?;
        }
        Ok((output, None))
    }

    pub async fn start_extended_command(&mut self) -> Result<(), SqlError> {
        if self.status() == b'E' {
            return Err(Self::aborted());
        }
        match &self.ownership {
            Ownership::FailedExplicit => Err(Self::aborted()),
            Ownership::Implicit(tx) | Ownership::Explicit(tx) => tx.committed.available(),
            Ownership::Idle => {
                // Capture before waiting for another session's catalog ownership.
                // Internal callers without a protocol message get a fresh epoch.
                let started_at = self
                    .message_time
                    .map_or_else(super::clock::MessageTime::now, Ok)?;
                let committed = self.lock().await?;
                self.start_implicit(committed, started_at);
                Ok(())
            }
        }
    }

    // Failed blocks allow separately prepared transaction-exit utilities, not
    // catalog-backed preparation. Plans must not borrow the working catalog.
    pub async fn prepare_extended<T, F>(&mut self, prepare: F) -> Result<T, SqlError>
    where
        F: FnOnce(&Catalog) -> Result<T, SqlError>,
    {
        let result = match self.start_extended_command().await {
            Ok(()) => match &self.ownership {
                Ownership::Implicit(tx) | Ownership::Explicit(tx) => prepare(&tx.working),
                _ => unreachable!("successful extended start owns a catalog"),
            },
            Err(error) => Err(error),
        };
        if result.is_err() {
            self.extended_error();
        }
        result
    }

    pub async fn execute_prepared_insert(
        &mut self,
        plan: engine::PreparedInsert,
        values: &[super::types::Value],
    ) -> Result<Output, SqlError> {
        let mut context = self.command_context();
        let result = match self.start_extended_command().await {
            Ok(()) => match &mut self.ownership {
                Ownership::Implicit(tx) | Ownership::Explicit(tx) => {
                    if tx.identity.read_only {
                        return Err(read_only_error("INSERT"));
                    }
                    context.transaction_timestamp = Some(tx.started_at.micros());
                    let mut changes = SequenceChanges::new();
                    let mut allocate = |working: &mut Catalog, id| {
                        mutate_sequence(
                            &mut tx.committed,
                            working,
                            (&mut self.sequence_currvals, &mut self.sequence_last),
                            &mut tx.points,
                            id,
                            None,
                            Some(&mut changes),
                        )
                        .map(super::Value::Integer)
                    };
                    let objects = super::large_object::Frame::new(&tx.working.objects);
                    let result = plan
                        .execute_with_sequence_access(
                            &mut tx.working,
                            values,
                            super::EvaluationContext {
                                objects: Some(&objects),
                                txid: Some(&tx.identity),
                                ..context
                            },
                            &mut allocate,
                        )
                        .and_then(|output| {
                            context.check_timeout()?;
                            Ok(output)
                        });
                    let messages = tx.identity.take_notices();
                    let notices = self.settings.allows_notice();
                    self.notices
                        .extend(messages.into_iter().filter(|n| n.info || notices));
                    // The transaction owns the database lock through publication.
                    // An INSERT error rolls back rows but still consumes its defaults.
                    let result = publish_sequences(&mut tx.committed, changes).and(result);
                    if result.is_ok() {
                        if let Some(changed) = objects.changes() {
                            tx.working.set_objects(changed);
                        }
                        tx.dirty = true;
                        tx.executed = true;
                    }
                    result
                }
                _ => unreachable!("successful extended start owns a catalog"),
            },
            Err(error) => Err(error),
        };
        if result.is_err() {
            self.extended_error();
        }
        result
    }

    pub async fn sync(&mut self) -> Result<SyncOutcome, SqlError> {
        if matches!(self.ownership, Ownership::Implicit(_)) {
            let Ownership::Implicit(mut tx) =
                std::mem::replace(&mut self.ownership, Ownership::Idle)
            else {
                unreachable!()
            };
            self.transaction_ended = true;
            self.snapshot_leases.clear();
            self.held_cursors = std::mem::take(&mut tx.cursors);
            let result = tx.commit(&self.endpoint);
            self.held_cursors.finish(result.is_ok());
            self.settings.finish(result.is_ok());
            self.temporary = result?;
        }
        Ok(SyncOutcome {
            status: self.status(),
            transaction_ended: std::mem::take(&mut self.transaction_ended),
        })
    }

    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "Extended execution precedes wire integration")
    )]
    pub async fn extended_query(
        &mut self,
        sql: &str,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        let result = async {
            let statement = self.parse_statement(sql, self.legacy_strings()).await?;
            // Failed blocks still permit transaction-exit commands.
            if !matches!(
                statement,
                Statement::Commit | Statement::PrepareTransaction | Statement::Rollback
            ) {
                self.start_extended_command().await?;
            }
            self.execute_statement(statement).await
        }
        .await;
        if result.is_err() {
            self.extended_error();
        }
        result
    }

    #[cfg(test)]
    pub async fn query(&mut self, sql: &str) -> Result<(Output, Option<SqlError>), SqlError> {
        let (output, notice, failure) = self.query_partial(sql).await?;
        match failure {
            Some(error) => Err(error),
            None => Ok((output, notice)),
        }
    }

    pub(crate) fn take_notices(&mut self) -> Vec<crate::sql::Notice> {
        std::mem::take(&mut self.notices)
    }

    pub(crate) async fn fast_call(
        &mut self,
        name: &'static str,
        values: Vec<(super::Value, super::Type)>,
    ) -> Result<Output, SqlError> {
        if matches!(self.ownership, Ownership::Implicit(_)) {
            return Err(Self::unsynchronized_query());
        }
        self.arm_statement();
        self.notices.clear();
        let args = values
            .into_iter()
            .map(|(v, t)| parser::Expr {
                kind: parser::ExprKind::Literal(v, t),
                position: 1,
            })
            .collect();
        let expr = parser::Expr {
            kind: parser::ExprKind::Call(name.into(), args),
            position: 1,
        };
        let query = parser::Select {
            distinct: false,
            distinct_on: Default::default(),
            unions: vec![],
            exists_keys: None,
            array_probe: false,
            memberships: vec![],
            items: vec![parser::Item::Expr(expr, None)],
            sources: vec![],
            filter: None,
            group_by: vec![],
            having: None,
            order: vec![],
            limit: None,
            with_ties: false,
            offset: None,
        };
        self.execute_statement(Statement::Select(query))
            .await
            .map(|(output, _)| output)
    }
    pub async fn query_partial(
        &mut self,
        sql: &str,
    ) -> Result<(Output, Option<SqlError>, Option<SqlError>), SqlError> {
        let mut failure = None;
        self.arm_statement();
        self.notices.clear();
        let result = if !self.simple_batch && matches!(self.ownership, Ownership::Implicit(_)) {
            Err(Self::unsynchronized_query())
        } else {
            match self.parse_statement(sql, self.legacy_strings()).await {
                Ok(Statement::Prepared(cmd)) => Box::pin(self.sql_prepared(*cmd, sql)).await,
                Ok(Statement::Do(body)) => {
                    self.execute_block(&body).await.map(|output| (output, None))
                }
                Ok(statement) => {
                    if let Statement::Administration(
                        super::parser::Administration::Operator(op),
                        _,
                    ) = &statement
                    {
                        for key in &op.warnings {
                            self.notices.extend(self.settings.warning(SqlError::new(
                                "01000",
                                format!("operator attribute \"{key}\" not recognized"),
                            )))
                        }
                    }
                    self.execute_statement_partial(statement, &mut failure)
                        .await
                }
                Err(error) => Err(error),
            }
        };
        let result = result.and_then(|(output, notice)| {
            let encoding = self.client_encoding();
            if !super::encoding::utf8(encoding) {
                for column in &output.columns {
                    super::encoding::encode(&column.name, encoding)?;
                }
            }
            Ok((output, notice))
        });
        self.finish_statement();
        if result.is_err() || failure.is_some() {
            self.fail();
        }
        result.map(|(output, notice)| (output, notice, failure))
    }

    async fn execute_block(&mut self, body: &str) -> Result<Output, SqlError> {
        if self.status() == b'E' {
            return Err(Self::aborted());
        }
        if self.read_only() {
            return Err(SqlError::new(
                "0A000",
                "anonymous blocks in read-only transactions are unsupported",
            ));
        }
        match &self.ownership {
            Ownership::Implicit(tx) | Ownership::Explicit(tx) => tx.committed.available()?,
            _ => {
                let _guard = self.lock().await?;
            }
        }
        let context = self.command_context();
        if let Some(commands) = parser::table_commands(body, context)? {
            let idle = matches!(self.ownership, Ownership::Idle);
            self.start_extended_command().await?;
            for stmt in commands {
                let stmt = if matches!(stmt, Statement::Select(_)) {
                    let (output, _) = self.execute_statement(stmt).await?;
                    let [row] = output.rows.as_slice() else {
                        return Err(SqlError::new("21000", "expected a single command row"));
                    };
                    let [super::Value::Text(sql)] = row.as_slice() else {
                        return Err(SqlError::new(
                            "22004",
                            "query string argument of EXECUTE is null",
                        ));
                    };
                    parser::table_command(sql, self.command_context())?
                } else {
                    stmt
                };
                self.execute_statement(stmt).await?;
            }
            if idle {
                self.sync().await?;
            }
            return Ok(Output::command("DO"));
        }
        if let Some(block) = parser::portal::anonymous(body, context)? {
            let idle = matches!(self.ownership, Ownership::Idle);
            self.start_extended_command().await?;
            let (Ownership::Explicit(tx) | Ownership::Implicit(tx)) = &mut self.ownership else {
                unreachable!()
            };
            let frame = cursors::Frame::new(&tx.working, &tx.cursors, None);
            frame.open(
                &block,
                super::EvaluationContext {
                    txid: Some(&tx.identity),
                    portals: Some(&frame),
                    ..context
                },
            )?;
            frame.finish(&mut tx.cursors)?;
            tx.executed = true;
            let notices = tx.identity.take_notices();
            if self.settings.allows_notice() {
                self.notices.extend(notices)
            }
            if idle {
                self.sync().await?;
            }
            return Ok(Output::command("DO"));
        }
        let result = parser::execute_anonymous(body, self.command_context(), &mut self.notices);
        if !self.settings.allows_notice() {
            self.notices.retain(|n| n.info);
        }
        let Some(program) = result? else {
            return Ok(Output::command("DO"));
        };
        let idle = matches!(self.ownership, Ownership::Idle);
        self.start_extended_command().await?;
        let context = self.evaluation_context();
        let (mut working, identity) = match &self.ownership {
            Ownership::Explicit(tx) | Ownership::Implicit(tx) => (tx.working.clone(), &tx.identity),
            _ => unreachable!(),
        };
        let objects = super::large_object::Frame::read_only(&working.objects);
        let context = super::EvaluationContext {
            txid: Some(identity),
            objects: Some(&objects),
            ..context
        };
        let mut notices = Vec::new();
        let mut settings = self.settings.clone();
        let result = program.run(
            &mut working,
            context,
            &mut notices,
            &mut settings,
            |statement| {
                if context.role_oid.is_some() {
                    return Err(temporary::outside_role_scope());
                }
                if self.uses_temporary(statement)? {
                    return Err(temporary::unsupported());
                }
                Ok(())
            },
        );
        self.notices.extend(notices.into_iter().filter_map(|n| {
            if n.warning {
                self.settings.warning(n)
            } else {
                self.settings.allows_notice().then_some(n)
            }
        }));
        let dirty = result?;
        self.settings = settings;
        let (Ownership::Explicit(tx) | Ownership::Implicit(tx)) = &mut self.ownership else {
            unreachable!()
        };
        if dirty {
            tx.working = working;
            tx.dirty = true;
        }
        tx.executed = true;
        if idle {
            self.sync().await?;
        }
        Ok(Output::command("DO"))
    }

    pub async fn start_copy(
        &mut self,
        sql: &str,
    ) -> Result<Option<super::copy_input::CopyInput>, SqlError> {
        let Ok(Statement::CopyFrom(mut name, columns, path, mut options)) = parser::parse_mode(
            sql,
            None,
            self.evaluation_context().search_path,
            self.legacy_strings(),
        ) else {
            return Ok(None);
        };
        if self.read_only() && !self.is_temporary(&name) {
            self.fail();
            return Err(read_only_error("COPY FROM"));
        }
        if !self.simple_batch && matches!(self.ownership, Ownership::Implicit(_)) {
            self.fail();
            return Err(Self::unsynchronized_query());
        }
        if self.switched_role().is_some() {
            self.fail();
            return Err(temporary::outside_role_scope());
        }
        // Resolve the destination once. An explicit public name can refer
        // to a different table with the same columns as a temporary one.
        let temporary = self.is_temporary(&name);
        let encoding = options
            .encoding
            .take()
            .unwrap_or_else(|| self.client_encoding().into());
        let mut context = self.command_context();
        if temporary {
            name.schema = None;
            context.search_path = super::SearchPath::Public;
        }
        let prepare = |catalog: &Catalog| {
            super::encoding::convert(&[], &encoding)?;
            if options.freeze {
                let message = if catalog.is_foreign_table(&name.name) {
                    "cannot perform COPY FREEZE on a foreign table"
                } else if catalog.partitioned(&name.name) {
                    "cannot perform COPY FREEZE on a partitioned table"
                } else {
                    "COPY FREEZE is unsupported"
                };
                return Err(SqlError::new("0A000", message));
            }
            let mut plan = engine::prepare_insert_with_context(
                name,
                columns.map(|names| names.into_iter().map(Into::into).collect()),
                vec![],
                catalog,
                &[],
                context.into(),
            )?;
            let relations = catalog.relation_names();
            plan.prepare_copy(
                &options,
                path.is_some(),
                catalog,
                context.with_relations(&relations),
            )?;
            Ok(plan)
        };
        let plan = if temporary {
            let result = self.start_extended_command().await.and_then(|()| {
                self.local_catalog()
                    .ok_or_else(|| SqlError::new("42P01", "temporary relation does not exist"))
                    .and_then(prepare)
            });
            if result.is_err() {
                self.fail();
            }
            result?
        } else {
            self.prepare_extended(prepare).await?
        };
        let mut input = super::copy_input::CopyInput::new(
            plan,
            path,
            options.csv,
            encoding,
            options.header,
            options.dialect,
        );
        input.binary = options.binary;
        input.temporary = temporary;
        Ok(Some(input))
    }

    pub async fn finish_copy(
        &mut self,
        input: super::copy_input::CopyInput,
    ) -> Result<Output, SqlError> {
        // COPY mode does not accept settings commands between CopyInResponse
        // and CopyDone, so these are the same settings used to start the COPY.
        let context = self.command_context();
        let mut result: Result<Output, SqlError> = async {
            let temporary = input.temporary;
            let (plan, rows) = input.finish()?;
            let output = if temporary {
                self.execute_temporary_copy(plan, rows)?
            } else {
                let plan = self
                    .prepare_extended(|catalog| {
                        plan.with_copy_rows_with_context(rows, catalog, context)
                    })
                    .await?;
                self.execute_prepared_insert(plan, &[]).await?
            };
            self.sync_copy().await?;
            Ok(output)
        }
        .await;
        if let Err(error) = &mut result {
            // COPY fields use synthetic expressions without SQL source locations.
            error.position = None;
            self.fail();
        }
        result
    }

    async fn execute_statement(
        &mut self,
        statement: Statement,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        let mut failure = None;
        let result = self
            .execute_statement_partial(statement, &mut failure)
            .await?;
        match failure {
            Some(error) => Err(error),
            None => Ok(result),
        }
    }

    async fn execute_statement_partial(
        &mut self,
        statement: Statement,
        failure: &mut Option<SqlError>,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        let Statement::ConditionalDrop(target, tag) = statement else {
            return self.execute_command(statement, failure).await;
        };
        if self.mixed_drop(&target) {
            return Err(temporary::unsupported());
        }
        let signature = parser::missing_signature(&target);
        match self.execute_command(*target, failure).await {
            Err(e) if parser::missing_target(tag, e.code) => {
                if self.settings.allows_notice() {
                    let message = match (tag, e.code, signature) {
                        ("DROP TRIGGER", "42704", _) => {
                            e.message.replacen(" for table ", " for relation ", 1)
                        }
                        (_, "42883", Some(name)) => format!("{name} does not exist"),
                        _ => e.message,
                    };
                    self.notices
                        .push(SqlError::new("00000", format!("{message}, skipping")));
                }
                Ok((Output::command(tag), None))
            }
            result => result,
        }
    }

    async fn execute_command(
        &mut self,
        mut statement: Statement,
        failure: &mut Option<SqlError>,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        self.check_statement_timeout()?;
        if matches!(statement, Statement::Empty) {
            return Ok((Output::command(""), None));
        }
        if matches!(
            statement,
            Statement::Commit | Statement::PrepareTransaction | Statement::Rollback
        ) {
            let preparing = matches!(statement, Statement::PrepareTransaction)
                && matches!(&self.ownership, Ownership::Explicit(tx) if !tx.failed);
            let commit = matches!(statement, Statement::Commit)
                && !matches!(&self.ownership,Ownership::Explicit(tx) if tx.failed);
            if commit && matches!(self.ownership, Ownership::Idle | Ownership::FailedExplicit) {
                // A retry cannot turn an uncertain durable commit into success.
                let _guard = self.lock().await?;
            }
            let tag = if commit { "COMMIT" } else { "ROLLBACK" };
            // Parse/Bind may own a working catalog without having entered an
            // implicit execution block. Such an exit still warns like idle.
            let warn_idle = matches!(&self.ownership, Ownership::Implicit(tx) if self.simple_batch || !tx.executed);
            let previous = std::mem::replace(&mut self.ownership, Ownership::Idle);
            self.failed_transaction_time = None;
            self.transaction_ended = true;
            self.snapshot_leases.clear();
            return match previous {
                Ownership::Implicit(mut tx) | Ownership::Explicit(mut tx) => {
                    self.held_cursors = std::mem::take(&mut tx.cursors);
                    if commit {
                        let result = tx.commit(&self.endpoint);
                        self.held_cursors.finish(result.is_ok());
                        self.settings.finish(result.is_ok());
                        self.temporary = result?;
                    } else {
                        self.held_cursors.finish(false);
                        if let (Some(base), Some(aborted)) = (&mut self.temporary, &tx.temporary) {
                            base.restore_headers(aborted, true)
                        }
                        self.settings.finish(false);
                        if preparing {
                            return Err(if tx.accessed_temp {
                                SqlError::new(
                                    "0A000",
                                    "cannot PREPARE a transaction that has operated on temporary objects",
                                )
                            } else {
                                SqlError::new("55000", "prepared transactions are disabled")
                            });
                        }
                    }
                    Ok((
                        Output::command(tag),
                        if warn_idle {
                            self.settings.warning(SqlError::new(
                                "25P01",
                                "there is no transaction in progress",
                            ))
                        } else {
                            None
                        },
                    ))
                }
                Ownership::FailedExplicit => Ok((Output::command("ROLLBACK"), None)),
                Ownership::Idle => Ok((
                    Output::command(tag),
                    self.settings.warning(SqlError::new(
                        "25P01",
                        "there is no transaction in progress",
                    )),
                )),
            };
        }
        if self.status() == b'E' && !matches!(statement, Statement::RollbackTo(_)) {
            return Err(Self::aborted());
        }
        if self.read_only() {
            match &statement {
                Statement::InsertCte(..) => return Err(read_only_error("INSERT")),
                Statement::LockRows(..) => return Err(read_only_error("SELECT FOR UPDATE")),
                Statement::Call(..) => return Err(read_only_error("CALL")),
                _ => (),
            }
        }
        self.validate_role_scope(&statement).await?;
        if !matches!(self.ownership, Ownership::Idle) {
            let tag = match &statement {
                Statement::Administration(
                    super::parser::Administration::RoleCommand(command),
                    _,
                ) => match command.as_ref() {
                    super::parser::RoleCommand::CreateDatabase(_) => Some("CREATE DATABASE"),
                    super::parser::RoleCommand::DropDatabase(_) => Some("DROP DATABASE"),
                    _ => None,
                },
                Statement::CreateTablespace(..) => Some("CREATE TABLESPACE"),
                Statement::DropTablespace(_) => Some("DROP TABLESPACE"),
                _ => None,
            };
            if let Some(tag) = tag {
                return Err(SqlError::new(
                    "25001",
                    format!("{tag} cannot run inside a transaction block"),
                ));
            }
        }
        let in_block = self.simple_batch
            || matches!(self.ownership, Ownership::Explicit(_))
            || matches!(&self.ownership, Ownership::Implicit(tx) if tx.executed);
        if in_block
            && matches!(&statement,Statement::HashMaintenance(name,None)|Statement::ReindexTable(name,false,_) if !self.is_temporary(name))
        {
            self.prepare_extended(|c| c.check_partition_reindex_block(&statement))
                .await?;
        }
        if let Statement::LockTable(name, mode, only) = &statement {
            if !in_block {
                return Err(SqlError::new(
                    "25P01",
                    "LOCK TABLE can only be used in transaction blocks",
                ));
            }
            let temporary = self.is_temporary(name);
            self.start_extended_command().await?;
            let context = self.command_context();
            let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership else {
                unreachable!()
            };
            let ids = if temporary {
                let mut local = name.clone();
                local.schema = None;
                let catalog = tx.temporary.as_ref().ok_or_else(|| {
                    SqlError::new("42P01", format!("relation \"{name}\" does not exist"))
                })?;
                let ids = catalog.lock_targets(
                    &local,
                    *only,
                    mode,
                    super::EvaluationContext {
                        search_path: super::SearchPath::Public,
                        ..context
                    },
                )?;
                tx.accessed_temp = true;
                ids
            } else {
                tx.working.lock_targets(name, *only, mode, context)?
            };
            tx.lock_relations(ids, mode);
            tx.executed = true;
            return Ok((Output::command("LOCK TABLE"), None));
        }
        if matches!(
            statement,
            Statement::Vacuum(..)
                | Statement::Rewrite(_, None)
                | Statement::ReindexScope(..)
                | Statement::ReindexTable(_, true, _)
                | Statement::ReindexIndex(_)
                | Statement::DropIndex(_, true)
                | Statement::CreateIndex(_, _, _, _, true, _)
        ) {
            return self
                .maintenance(statement, in_block)
                .await
                .map(|out| (out, None));
        }
        if let Statement::Savepoint(name) | Statement::Release(name) | Statement::RollbackTo(name) =
            &statement
        {
            let Ownership::Explicit(tx) = &mut self.ownership else {
                return Err(if matches!(self.ownership, Ownership::FailedExplicit) {
                    Self::aborted()
                } else {
                    let command = match statement {
                        Statement::Savepoint(_) => "SAVEPOINT",
                        Statement::Release(_) => "RELEASE SAVEPOINT",
                        _ => "ROLLBACK TO SAVEPOINT",
                    };
                    SqlError::new(
                        "25P01",
                        format!("{command} can only be used in transaction blocks"),
                    )
                });
            };
            if matches!(statement, Statement::Savepoint(_)) {
                if tx.points.len() >= 8 {
                    return Err(SqlError::new("54000", "savepoint nesting limit exceeded"));
                }
                tx.points.push(Savepoint {
                    held: tx.held.clone(),
                    relations: tx.relations.clone(),
                    large_mark: tx.identity.large.lock().unwrap().mark(),
                    cursor_mark: tx.cursors.mark(),
                    notification_count: tx.notifications.len(),
                    temporary: tx.temporary.clone(),
                    name: name.clone(),
                    working: tx.working.clone(),
                    dirty: tx.dirty,
                    settings: self.settings.clone(),
                });
                return Ok((Output::command("SAVEPOINT"), None));
            }
            let index = tx
                .points
                .iter()
                .rposition(|p| &p.name == name)
                .ok_or_else(|| {
                    SqlError::new("3B001", format!("savepoint \"{name}\" does not exist"))
                })?;
            if matches!(statement, Statement::Release(_)) {
                tx.points.truncate(index);
                return Ok((Output::command("RELEASE"), None));
            }
            tx.points.truncate(index + 1);
            let point = &tx.points[index];
            tx.notifications.truncate(point.notification_count);
            tx.held.clone_from(&point.held);
            tx.relations.clone_from(&point.relations);
            tx.identity.large.lock().unwrap().rollback(point.large_mark);
            tx.cursors.rollback(point.cursor_mark);
            let aborted = std::mem::replace(&mut tx.temporary, point.temporary.clone());
            if let (Some(base), Some(aborted)) = (&mut tx.temporary, aborted) {
                base.restore_headers(&aborted, false)
            }
            tx.working = point.working.clone();
            tx.working.merge_sequence_state(&tx.committed.catalog);
            tx.working.merge_relation_allocator(&tx.committed.catalog);
            tx.dirty = point.dirty;
            tx.failed = false;
            self.settings.restore(&point.settings);
            return Ok((Output::command("ROLLBACK"), None));
        }
        if let Statement::Cursor(mut command) = statement {
            let context = self.command_context();
            let mode = self.settings.composite_type_mismatch();
            let mut warnings = Vec::new();
            let local = match &mut *command {
                super::parser::CursorCommand::Declare(_, query, _) => self.local_cursor(query)?,
                _ => self.has_temporary_tables(),
            };
            if !matches!(self.ownership, Ownership::Explicit(_))
                && matches!(
                    &*command,
                    super::parser::CursorCommand::Declare(_, _, false)
                )
            {
                return Err(SqlError::new(
                    "25P01",
                    "DECLARE CURSOR can only be used in transaction blocks",
                ));
            }
            if matches!(self.ownership, Ownership::Idle) {
                let db = self.lock().await?;
                let catalog = if local {
                    self.temporary
                        .as_deref()
                        .ok_or_else(temporary::unsupported)?
                } else {
                    &db.catalog
                };
                let output =
                    self.held_cursors
                        .run(*command, catalog, context, mode, &mut warnings)?;
                self.held_cursors.finish(true);
                drop(db);
                self.notices.extend(
                    warnings
                        .into_iter()
                        .filter_map(|w| self.settings.warning(w)),
                );
                return Ok((output, None));
            }
            let (Ownership::Explicit(tx) | Ownership::Implicit(tx)) = &mut self.ownership else {
                return Err(Self::aborted());
            };
            tx.executed = true;
            let output = tx.cursors.run(
                *command,
                if local {
                    tx.temporary.as_deref().ok_or_else(temporary::unsupported)?
                } else {
                    &tx.working
                },
                context,
                mode,
                &mut warnings,
            )?;
            self.notices.extend(
                warnings
                    .into_iter()
                    .filter_map(|w| self.settings.warning(w)),
            );
            return Ok((output, None));
        }
        if let Statement::Load(path) = &statement {
            super::regress_module::load(path)?;
            return Ok((Output::command("LOAD"), None));
        }
        if let Statement::Notify(command) = statement {
            let idle = matches!(self.ownership, Ownership::Idle);
            self.start_extended_command().await?;
            let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership else {
                unreachable!()
            };
            let tag = command.stage(&mut tx.notifications)?;
            tx.executed = true;
            if idle {
                self.sync().await?;
            }
            return Ok((Output::command(tag), None));
        }
        if self.mixed_drop(&statement) {
            let Statement::Drop(names, false, false) = statement else {
                return Err(temporary::unsupported());
            };
            let (local, public) = names.into_iter().partition(|n| self.is_temporary(n));
            let idle = matches!(self.ownership, Ownership::Idle);
            self.start_extended_command().await?;
            // One implicit transaction spans both catalogs. Each group still
            // checks dependencies against all other targets in its namespace.
            Box::pin(self.execute_statement(Statement::Drop(local, false, false))).await?;
            let result =
                Box::pin(self.execute_statement(Statement::Drop(public, false, false))).await?;
            if idle {
                self.sync().await?;
            }
            return Ok(result);
        }
        if matches!(statement, Statement::Analyze(None)) && self.has_temporary_tables() {
            self.execute_temporary(Statement::Analyze(None)).await?;
        }
        let consumer = if let Statement::InsertCte(write, labels, select) = statement {
            statement = *write;
            Some((labels, select))
        } else {
            None
        };
        if self.uses_temporary(&mut statement)? {
            if consumer.is_some() {
                return Err(SqlError::new(
                    "0A000",
                    "temporary INSERT WITH is unsupported",
                ));
            }
            return self
                .execute_temporary(statement)
                .await
                .map(|out| (out, None));
        }
        if let Statement::Drop(names, ..) = &statement
            && let Some(local) = self.local_catalog()
        {
            match &self.ownership {
                Ownership::Idle => local.guard_view_inputs(&self.lock().await?.catalog, names)?,
                Ownership::Explicit(tx) | Ownership::Implicit(tx) => {
                    local.guard_view_inputs(&tx.working, names)?
                }
                Ownership::FailedExplicit => return Err(Self::aborted()),
            }
        }
        if let Statement::Mutation(_, _, _, scope, _) = &mut statement {
            if let Some(current) = &mut scope.current {
                let Ownership::Explicit(tx) = &self.ownership else {
                    return Err(SqlError::new(
                        "34000",
                        format!("cursor \"{}\" does not exist", current.cursor),
                    ));
                };
                current.address = Some(tx.cursors.current(&current.cursor)?);
            }
        }
        // Explicit transactions already hold the database mutex for their
        // lifetime. A locking read retains that lock through commit.
        if let Statement::LockRows(query) = statement {
            statement = Statement::Select(*query)
        }
        if matches!(
            statement,
            Statement::Insert(..) | Statement::InsertSelect(..)
        ) {
            if self.read_only() {
                return Err(read_only_error("INSERT"));
            }
            let idle = matches!(self.ownership, Ownership::Idle);
            self.start_extended_command().await?;
            let catalog = match &self.ownership {
                Ownership::Implicit(tx) | Ownership::Explicit(tx) => &tx.working,
                _ => unreachable!(),
            };
            let context = self.evaluation_context();
            let objects = super::large_object::Frame::new(&catalog.objects);
            let plan = match statement {
                Statement::Insert(name, columns, inputs, returning, conflict, queries) => {
                    engine::prepare_insert_values(
                        name,
                        columns,
                        inputs,
                        queries,
                        catalog,
                        None,
                        context.into(),
                    )?
                    .with_returning(&returning)?
                    .with_conflict(conflict)
                }
                Statement::InsertSelect(name, columns, select, returning, conflict) => {
                    engine::prepare_insert_select(
                        name,
                        columns,
                        *select,
                        catalog,
                        super::EvaluationContext {
                            objects: Some(&objects),
                            ..context
                        },
                        conflict,
                        &[],
                    )?
                    .with_returning(&returning)?
                }
                _ => unreachable!(),
            };
            let output = if let Some((labels, consumer)) = consumer {
                // Bind before executing the write. The SELECT uses the original
                // snapshot and can only read the materialized RETURNING rows.
                let mut columns = plan.describe();
                if labels.len() > columns.len() {
                    return Err(SqlError::new(
                        "42P10",
                        "too many column names for WITH query",
                    ));
                }
                for (column, label) in columns.iter_mut().zip(labels) {
                    column.name = label;
                }
                let snapshot = catalog.clone();
                match *consumer {
                    Statement::Select(select) => {
                        let outer = engine::prepare_select_with_parameters_with_context(
                            select,
                            &snapshot,
                            &[],
                            super::types::BindingContext {
                                working_columns: &columns,
                                ..context.into()
                            },
                        )?;
                        let rows = self.execute_prepared_insert(plan, &[]).await?;
                        let result = outer.execute_with_context(
                            &[],
                            super::EvaluationContext {
                                working_rows: Some(&rows.rows),
                                ..context
                            },
                        );
                        if result.is_err() {
                            self.extended_error();
                        }
                        result?
                    }
                    Statement::InsertSelect(name, targets, select, returning, None) => {
                        if self.is_temporary(&name) {
                            return Err(SqlError::new(
                                "0A000",
                                "temporary INSERT WITH is unsupported",
                            ));
                        }
                        if let Some(actor) = context.role_oid {
                            snapshot.check_insert_role(&name.name, actor)?;
                        }
                        let prepare = |rows: &[Vec<super::Value>]| {
                            engine::prepare_insert_select(
                                name.clone(),
                                targets.clone(),
                                (*select).clone(),
                                &snapshot,
                                super::EvaluationContext {
                                    working_rows: Some(rows),
                                    ..context
                                },
                                None,
                                &columns,
                            )?
                            .with_returning(&returning)
                        };
                        // Type-check even an empty source before running the producer.
                        prepare(&[])?;
                        let rows = self.execute_prepared_insert(plan, &[]).await?;
                        let outer = prepare(&rows.rows).inspect_err(|_| self.extended_error())?;
                        self.execute_prepared_insert(outer, &[]).await?
                    }
                    _ => unreachable!("parser restricts INSERT WITH consumers"),
                }
            } else {
                self.execute_prepared_insert(plan, &[]).await?
            };
            if let Some(changed) = objects.changes() {
                let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership
                else {
                    unreachable!()
                };
                tx.working.set_objects(changed);
                tx.dirty = true;
            }
            if idle {
                super::encoding::check_output(&output, self.client_encoding(), context)?;
                self.sync().await?;
            }
            return Ok((output, None));
        }
        if let Statement::Explain(select, true, parser::ExplainMode::Plan) = &statement
            && let Some(projection) = sequence_projection::Projection::bind(select)
        {
            return Box::pin(self.project_sequence(projection, true, failure)).await;
        }
        if let Statement::Select(select) = &statement {
            if let Some(projection) = sequence_projection::Projection::bind(select) {
                return Box::pin(self.project_sequence(projection, false, failure)).await;
            }
            if let Some(out) = Box::pin(self.lateral_stats(select, failure)).await? {
                return Ok((out, None));
            }
            if let Some(out) = self.brin_call(select).await? {
                return Ok((out, None));
            }
            if let Some(out) = self.restore_stats(select).await? {
                return Ok((out, None));
            }
            if let Some(out) = Box::pin(self.advisory_select(select)).await? {
                return Ok((out, None));
            }
            if let Some(call) = super::session_call::Call::prepare(select, None)? {
                let idle = matches!(self.ownership, Ownership::Idle);
                self.start_extended_command().await?;
                let output = self.execute_session_call(&call, &[]).await?;
                if idle {
                    self.sync().await?;
                }
                return Ok((output, None));
            }
            let direct = matches!(select.items.as_slice(), [super::parser::Item::Expr(super::parser::Expr { kind: super::parser::ExprKind::Call(name, _), .. }, _)] if super::sequence::call::function(name).is_some());
            if direct {
                let idle = matches!(self.ownership, Ownership::Idle);
                self.start_extended_command().await?;
                let call = if let Some(call) = self.local_sequence_call(select)? {
                    call
                } else {
                    match &self.ownership {
                        Ownership::Implicit(tx) | Ownership::Explicit(tx) => SequenceCall::prepare(
                            select,
                            &tx.working,
                            self.evaluation_context().search_path,
                        )?
                        .ok_or_else(|| SqlError::new("XX000", "sequence call disappeared"))?,
                        _ => unreachable!(),
                    }
                };
                let output = match self.execute_sequence_call(&call) {
                    Ok(result) => result,
                    Err(error) => {
                        *failure = Some(error);
                        let mut result = Output::command("SELECT 0");
                        result.is_query = true;
                        result.columns = call.columns();
                        return Ok((result, None));
                    }
                };
                if idle {
                    self.sync().await?;
                }
                return Ok((output, None));
            }
        }
        if let Statement::Begin(mode, read_only, tag) = statement {
            if matches!(self.ownership, Ownership::Explicit(_)) {
                return Ok((
                    Output::command(tag),
                    self.settings.warning(SqlError::new(
                        "25001",
                        "there is already a transaction in progress",
                    )),
                ));
            }
            if matches!(self.ownership, Ownership::Idle) {
                self.start_extended_command().await?;
            }
            let Ownership::Implicit(mut tx) =
                std::mem::replace(&mut self.ownership, Ownership::Idle)
            else {
                unreachable!()
            };
            // The transaction owns the database lock until it ends. No other
            // session can publish a newer committed snapshot during the block.
            // Only serializable transactions need predicate read tracking.
            tx.isolation = mode;
            tx.identity.read_only = read_only;
            if mode == parser::Isolation::Serializable {
                tx.reads = Some(Default::default())
            }
            self.ownership = Ownership::Explicit(tx);
            return Ok((Output::command(tag), None));
        }
        if let Statement::Drop(names, ..) | Statement::Truncate(names, _) = &statement {
            let command = if matches!(statement, Statement::Drop(..)) {
                "DROP TABLE"
            } else {
                "TRUNCATE"
            };
            self.snapshot_leases
                .retain(|lease| lease.strong_count() > 0);
            if let Some(name) = names.iter().find(|name| {
                name.public_visible()
                    && self
                        .snapshot_leases
                        .iter()
                        .filter_map(std::sync::Weak::upgrade)
                        .any(|lease| lease.references_table(&name.name))
            }) {
                return Err(SqlError::new(
                    "55006",
                    format!(
                        "cannot {command} \"{name}\" because it is being used by active queries in this session"
                    ),
                ));
            }
        }
        if matches!(statement, Statement::Checkpoint) {
            match &mut self.ownership {
                Ownership::Implicit(tx) | Ownership::Explicit(tx) => {
                    tx.committed.checkpoint()?;
                    tx.executed = true;
                }
                Ownership::Idle => self.lock().await?.checkpoint()?,
                Ownership::FailedExplicit => return Err(Self::aborted()),
            }
            return Ok((Output::command("CHECKPOINT"), None));
        }
        if let Statement::Setting(command) = statement {
            match &self.ownership {
                Ownership::Implicit(tx) | Ownership::Explicit(tx) => tx.committed.available()?,
                Ownership::Idle => {
                    let _guard = self.lock().await?;
                }
                Ownership::FailedExplicit => return Err(Self::aborted()),
            }
            let result = if let super::settings::SettingsCommand::Show { name } = &command
                && matches!(
                    name.as_str(),
                    "transaction_isolation" | "transaction_read_only"
                ) {
                let mut output = command_result(
                    name.clone(),
                    super::Type::Text,
                    Some(super::Value::Text(
                        if name == "transaction_read_only" {
                            if self.read_only() { "on" } else { "off" }
                        } else {
                            self.evaluation_context().isolation.name()
                        }
                        .into(),
                    )),
                );
                output.tag = "SHOW".into();
                (output, None)
            } else if self.role_setting(&command).await? {
                (
                    Output::command(
                        if matches!(command, super::settings::SettingsCommand::Reset { .. }) {
                            "RESET"
                        } else {
                            "SET"
                        },
                    ),
                    None,
                )
            } else {
                let validated = if let super::settings::SettingsCommand::Set {
                    name,
                    value: Some(value),
                    ..
                } = &command
                    && name == "default_table_access_method"
                    && !value.is_empty()
                {
                    let result = match &self.ownership {
                        Ownership::Implicit(tx) | Ownership::Explicit(tx) => {
                            tx.working.table_method(value)
                        }
                        Ownership::Idle => self.lock().await?.catalog.table_method(value),
                        Ownership::FailedExplicit => return Err(Self::aborted()),
                    };
                    match result {
                        Ok(_) => true,
                        Err(e) if e.code == "42704" => false,
                        Err(e) => return Err(e),
                    }
                } else {
                    false
                };
                self.settings
                    .execute_checked(command, in_block, validated)?
            };
            if let Ownership::Implicit(tx) | Ownership::Explicit(tx) = &mut self.ownership {
                tx.executed = true;
            }
            return Ok(result);
        }
        if let Statement::Administration(super::parser::Administration::DropRole(names, _), _) =
            &statement
        {
            if let Some(local) = self.local_catalog() {
                for name in names {
                    let id = match &self.ownership {
                        Ownership::Explicit(tx) | Ownership::Implicit(tx) => {
                            tx.working.resolve_role(&self.user, name)
                        }
                        Ownership::Idle => {
                            self.lock().await?.catalog.resolve_role(&self.user, name)
                        }
                        Ownership::FailedExplicit => return Err(Self::aborted()),
                    };
                    if id.is_ok_and(|id| local.temp_owned_by(id)) {
                        return Err(SqlError::new(
                            "2BP01",
                            format!(
                                "role \"{name}\" cannot be dropped because some objects depend on it"
                            ),
                        ));
                    }
                }
            }
        }
        if let Statement::GrantSelect(_, _, _, _, user)
        | Statement::Administration(_, user)
        | Statement::LoginEvent(_, user) = &mut statement
        {
            user.clone_from(&self.user);
        }
        let write = matches!(
            statement,
            Statement::CreateTablespace(..)
                | Statement::DropTablespace(_)
                | Statement::GrantSelect(..)
                | Statement::LoginEvent(..)
                | Statement::SchemaGrant(..)
                | Statement::DetachPartition(..)
                | Statement::AttachPartition(..)
                | Statement::AttachIndex(..)
                | Statement::IndexColumn(..)
                | Statement::GinOptions(..)
                | Statement::HashMaintenance(..)
                | Statement::Rewrite(..)
                | Statement::ReindexScope(..)
                | Statement::ReindexTable(..)
                | Statement::ReindexIndex(_)
                | Statement::Analyze(_)
                | Statement::Create(..)
                | Statement::CreateAs(..)
                | Statement::CreateView(..)
                | Statement::Materialized(..)
                | Statement::DropView(..)
                | Statement::CommentIndex(..)
                | Statement::CommentStatistics(..)
                | Statement::CommentConstraint(..)
                | Statement::CommentView(..)
                | Statement::Administration(..)
                | Statement::CreateSchema(..)
                | Statement::Statistics(..)
                | Statement::CreateHashClass(..)
                | Statement::CreateFunction(..)
                | Statement::AggregateDdl(..)
                | Statement::DropRoutine(..)
                | Statement::Call(..)
                | Statement::CreateTrigger(..)
                | Statement::Collation(..)
                | Statement::WriteRule(..)
                | Statement::DropTrigger(..)
                | Statement::CreateExtension(..)
                | Statement::CommentExtension(..)
                | Statement::CommentRelation(..)
                | Statement::ChangeEnum(..)
                | Statement::AddEnumValue(_)
                | Statement::CastDdl(_)
                | Statement::CreateEnum(..)
                | Statement::CreateRange(..)
                | Statement::NullConstraint(..)
                | Statement::SetPersistence(..)
                | Statement::ClusterMark(..)
                | Statement::ReplicaIdentity(..)
                | Statement::AlterNotNull(..)
                | Statement::AlterDefault(..)
                | Statement::AddForeignKey(..)
                | Statement::AddCheck(..)
                | Statement::AddKey(..)
                | Statement::AddPrimaryKey(..)
                | Statement::CreateIndex(..)
                | Statement::DropIndex(..)
                | Statement::DatabaseAcl(..)
                | Statement::CatalogOptions(..)
                | Statement::ColumnStorage(..)
                | Statement::SetAccessMethod(..)
                | Statement::StorageOptions(..)
                | Statement::ChangeColumn(..)
                | Statement::DropConstraint(..)
                | Statement::AlterSequenceOwner(..)
                | Statement::Mutation(..)
                | Statement::Insert(..)
                | Statement::Truncate(..)
                | Statement::Drop(..)
                | Statement::CreateSequence(..)
                | Statement::DropSequence(..)
        );
        if write && self.read_only() {
            let tag = match &statement {
                Statement::Create(..) | Statement::CreateAs(..) => "CREATE TABLE",
                Statement::Drop(..) => "DROP TABLE",
                Statement::Truncate(..) => "TRUNCATE TABLE",
                Statement::Mutation(..) => "modification",
                _ => "write",
            };
            return Err(read_only_error(tag));
        }
        let path = self.settings.search_path().to_owned();
        let method = self.settings.default_method().to_owned();
        let context = super::EvaluationContext {
            path_text: Some(&path),
            default_method: Some(&method),
            ..self.command_context()
        };
        let notice_for = |catalog: &Catalog, statement: &Statement| {
            if let Statement::CreateExtension(name, _, true) = statement {
                if catalog.enum_types().extension_installed(name) {
                    return Some(SqlError::new(
                        "42710",
                        format!("extension \"{name}\" already exists, skipping"),
                    ));
                }
            }
            None
        };
        let notice;
        let mut notices = Vec::new();
        // Notices already emitted during a statement survive a subsequent
        // execution error even though the candidate catalog is discarded.
        let allow_notice = self.settings.allows_notice();
        let changes = std::sync::Mutex::new([None; 2]);
        let select_rows = |select: parser::Select,
                           catalog: &Catalog,
                           local: Option<&Catalog>,
                           failure: &mut Option<SqlError>,
                           reads: Option<&mut ReadLocks>,
                           identity: &super::txid::Transaction,
                           cursors: &mut cursors::Cursors| {
            let objects = super::large_object::Frame::new(&catalog.objects);
            let frame = cursors::Frame::new(catalog, cursors, None);
            let dynamic = engine::dynamic::Frame {
                catalog,
                local,
                changes: &changes,
            };
            let context = super::EvaluationContext {
                objects: Some(&objects),
                dynamic: reads.is_none().then_some(&dynamic),
                txid: Some(identity),
                portals: Some(&frame),
                ..context
            };
            let mut combined = local.map(|temporary| catalog.with_temporary_classes(temporary));
            if let (Some(view),Some(temporary))=(&mut combined,local)
                && select.sources.iter().any(|s|matches!(s,parser::Source::Table(n,_) if n.name=="pg_attribute" && n.catalog_visible())){
                view.include_temporary_attributes(temporary)?;
            }
            let catalog = combined.as_ref().unwrap_or(catalog);
            let zones=if select.sources.iter().any(|s|matches!(s,parser::Source::Table(n,_) if matches!(n.name.as_str(),"pg_timezone_names"|"pg_timezone_abbrevs") && n.catalog_visible())){
                Some(catalog.with_zone_views(context,context.abbreviation_set.name())?)
            }else{None};
            let catalog = zones.as_ref().unwrap_or(catalog);
            let runtime=if select.sources.iter().any(|s|matches!(s,parser::Source::Table(n,_) if matches!(n.name.as_str(),"pg_stat_slru"|"pg_stat_wal") && n.catalog_visible())){
                Some(catalog.with_runtime_stats()?)
            }else{None};
            let catalog = runtime.as_ref().unwrap_or(catalog);
            let progress = catalog.with_copy_progress(&select, context, &[]);
            let catalog = progress.as_ref().unwrap_or(catalog);
            let planner_catalog=if select.sources.iter().any(|s|matches!(s,parser::Source::Table(n,_) if n.name=="pg_settings" && n.catalog_visible())){
                Some(catalog.with_planner_settings(self.settings.planner_rows()?))
            }else{None};
            let catalog = planner_catalog.as_ref().unwrap_or(catalog);
            let memory_catalog=select.sources.iter().any(|s|matches!(s,parser::Source::Table(n,_) if n.name=="pg_backend_memory_contexts" && n.catalog_visible())).then(|| catalog.with_memory_contexts(cursors.memory_rows(&self.prepared,&self.sequence_currvals)));
            let catalog = memory_catalog.as_ref().unwrap_or(catalog);
            let cursor_catalog = matches!(select.sources.as_slice(),[parser::Source::Table(n,_)] if n.name=="pg_cursors" && n.catalog_visible()).then(||catalog.with_cursors(frame.rows()));
            let catalog = cursor_catalog.as_ref().unwrap_or(catalog);
            let session_catalog = sql_prepare::view(&select, catalog, &self.prepared, context)?;
            let catalog = session_catalog.as_ref().unwrap_or(catalog);
            let mut plan = engine::prepare_select_with_parameters_with_context(
                select,
                catalog,
                &[],
                context.into(),
            )?;
            plan.fold_cases()?;
            if let Some(locks) = reads {
                plan.record_reads(catalog, context.scans, locks)?
            }
            let (output, error) = plan.execute_partial(&[], context);
            *failure = error;
            if failure.is_none() {
                frame.finish(cursors)?;
            }
            Ok::<_, SqlError>((output, objects.changes()))
        };
        let output = match &mut self.ownership {
            Ownership::Implicit(tx) | Ownership::Explicit(tx) => {
                tx.committed.available()?;
                if let Some(call) = table_call(&statement, &tx.working, context)? {
                    return self.execute_table_call(call, false, failure).await;
                }
                notice = notice_for(&tx.working, &statement);
                if let Statement::Select(select) = statement {
                    if tx.dirty {
                        tx.identity.assign();
                    }
                    let (output, objects) = select_rows(
                        select,
                        &tx.working,
                        tx.temporary.as_deref(),
                        failure,
                        tx.reads.as_mut(),
                        &tx.identity,
                        &mut tx.cursors,
                    )?;
                    if failure.is_none()
                        && let Some(changed) = objects
                    {
                        tx.working.set_objects(changed);
                        tx.dirty = true;
                    }
                    let messages = tx.identity.take_notices();
                    if self.settings.allows_notice() {
                        self.notices.extend(messages);
                    }
                    tx.executed = true;
                    if failure.is_none() {
                        for command in engine::dynamic::changes(changes) {
                            self.settings.execute(command, in_block)?;
                        }
                    }
                    return Ok((output, notice));
                }
                let analyzed = match &statement {
                    Statement::Analyze(target) => Some(target.clone()),
                    _ => None,
                };
                tx.working.check_temporary_range_drop(
                    tx.temporary.as_deref(),
                    &statement,
                    context.role_oid,
                )?;
                let result = tx.committed.execute_working(
                    &mut tx.working,
                    tx.temporary.as_deref(),
                    statement,
                    &mut notices,
                    super::EvaluationContext {
                        txid: Some(&tx.identity),
                        ..context
                    },
                );
                notices.extend(tx.identity.take_notices());
                let output = result.inspect_err(|_| {
                    if allow_notice {
                        self.notices.append(&mut notices);
                    }
                })?;
                context.check_timeout()?;
                if let Some(target) = analyzed {
                    // pg_class estimates survive rollback. Column samples do not.
                    let mut updated = tx.committed.catalog.clone();
                    updated.copy_estimates(&tx.working, target.as_ref());
                    tx.committed.publish(updated)?;
                    for point in &mut tx.points {
                        point.working.copy_estimates(&tx.working, target.as_ref());
                    }
                }
                tx.dirty |= write;
                tx.executed = true;
                output
            }
            Ownership::Idle => {
                let mut catalog = self.lock().await?;
                if let Some(call) = table_call(&statement, &catalog.catalog, context)? {
                    let started_at = self
                        .message_time
                        .map_or_else(super::clock::MessageTime::now, Ok)?;
                    self.start_implicit(catalog, started_at);
                    return self.execute_table_call(call, true, failure).await;
                }
                notice = notice_for(&catalog.catalog, &statement);
                if let Statement::Select(select) = statement {
                    let mut identity =
                        super::txid::Transaction::for_session(&self.random, &self.file_roots);
                    let (output, objects) = select_rows(
                        select,
                        &catalog.catalog,
                        self.temporary.as_deref(),
                        failure,
                        None,
                        &identity,
                        &mut self.held_cursors,
                    )?;
                    self.held_cursors.finish(failure.is_none());
                    if failure.is_none()
                        && let Some(changed) = objects
                    {
                        super::encoding::check_output(&output, self.client_encoding(), context)?;
                        context.check_timeout()?;
                        let mut working = catalog.catalog.clone();
                        working.set_objects(changed);
                        catalog.publish_transaction(working)?;
                    }
                    identity.complete(failure.is_none());
                    if failure.is_none() {
                        for command in engine::dynamic::changes(changes) {
                            self.settings.execute(command, in_block)?;
                        }
                    }
                    drop(catalog);
                    if self.settings.allows_notice() {
                        self.notices.extend(identity.take_notices());
                    }
                    return Ok((output, notice));
                }
                if write {
                    catalog.catalog.check_temporary_range_drop(
                        self.temporary.as_deref(),
                        &statement,
                        context.role_oid,
                    )?;
                    let mut working = catalog.catalog.clone();
                    let mut identity =
                        super::txid::Transaction::for_session(&self.random, &self.file_roots);
                    let result = catalog.execute_working(
                        &mut working,
                        self.temporary.as_deref(),
                        statement,
                        &mut notices,
                        super::EvaluationContext {
                            txid: Some(&identity),
                            ..context
                        },
                    );
                    notices.extend(identity.take_notices());
                    let output = result.inspect_err(|_| {
                        if allow_notice {
                            self.notices.append(&mut notices);
                        }
                    })?;
                    super::encoding::check_output(&output, self.client_encoding(), context)?;
                    context.check_timeout()?;
                    catalog.publish_transaction(working)?;
                    identity.complete(true);
                    output
                } else {
                    engine::execute_with_context(statement, &mut catalog.catalog, context)?
                }
            }
            Ownership::FailedExplicit => return Err(Self::aborted()),
        };
        if self.settings.allows_notice() {
            self.notices.extend(notices);
        } else {
            self.notices.extend(
                notices
                    .into_iter()
                    .filter(|n| n.code.starts_with("01"))
                    .filter_map(|n| self.settings.warning(n)),
            );
        }
        Ok((output, notice))
    }
}

struct TableCall {
    notice_loop: Option<String>,
    commands: Vec<Statement>,
    label: String,
    ty: super::Type,
    value: super::Value,
    ddl: Option<super::routines::DdlBlock>,
}

fn table_call(
    stmt: &Statement,
    catalog: &Catalog,
    context: super::EvaluationContext,
) -> Result<Option<TableCall>, SqlError> {
    let Statement::Select(query) = stmt else {
        return Ok(None);
    };
    let [parser::Item::Expr(expr, alias)] = query.items.as_slice() else {
        return Ok(None);
    };
    let (schema, name, args) = match &expr.kind {
        parser::ExprKind::Call(name, args) => ("public", name, args),
        parser::ExprKind::RoutineCall(name, args) => {
            (name.schema.as_deref().unwrap_or("public"), &name.name, args)
        }
        _ => return Ok(None),
    };
    if !query.sources.is_empty()
        || !query.memberships.is_empty()
        || !query.unions.is_empty()
        || query.distinct
        || query.filter.is_some()
        || !query.order.is_empty()
        || query.limit.is_some()
        || query.offset.is_some()
        || query.having.is_some()
        || !query.group_by.is_empty()
        || context.search_path != super::SearchPath::Public
        || context.role_oid.is_some_and(|id| id != 10)
    {
        return Ok(None);
    }
    let registry = catalog.routine_registry();
    // Resolve overloads through the normal binder. Only intercept calls
    // that may need mutable access to the catalog.
    let mut has_ddl = false;
    for (_, routine) in registry.named(schema, name) {
        if routine
            .sql
            .as_ref()
            .is_some_and(|sig| sig.args.len() == args.len())
            && (routine.scalar_lookup()?.is_some()
                || routine.ddl_block()?.is_some()
                || parser::function::index_ddl(routine)?.is_some()
                || parser::local_sql::compile(routine)?.is_some()
                || parser::local_sql::Formatted::parse(routine)?.is_some())
        {
            has_ddl = true;
            break;
        }
    }
    if has_ddl {
        use super::bind;
        let context = super::EvaluationContext {
            enums: Some(catalog.enum_types()),
            routines: Some(registry),
            ..context
        };
        let bound = bind::bind_with_context(expr, &[], context.into())?;
        let bind::Kind::SqlCall(call, values) = bound.kind else {
            return Ok(None);
        };
        let definition = &registry.definitions[&call.oid];
        if let Some(mut query) = definition.scalar_lookup()? {
            let [arg] = values.as_slice() else {
                unreachable!()
            };
            if !super::routines::scalar(arg) {
                return Err(SqlError::new("0A000", "unsupported SQL lookup argument"));
            }
            let input = bind::evaluate(arg, &[], &[], context)?;
            let Some(parser::ExprKind::Binary(_, _, right)) =
                query.filter.as_mut().map(|e| &mut e.kind)
            else {
                unreachable!()
            };
            right.kind = parser::ExprKind::Literal(input, super::Type::Text);
            query.limit = Some(parser::Expr {
                position: 1,
                kind: parser::ExprKind::Literal(super::Value::Integer(1), super::Type::Int4),
            });
            return Ok(Some(TableCall {
                commands: vec![Statement::Select(query)],
                label: alias.clone().unwrap_or(bound.label),
                ty: bound.ty,
                value: super::Value::Null,
                ddl: None,
                notice_loop: None,
            }));
        }
        if let Some(format) = parser::local_sql::Formatted::parse(definition)? {
            let mut inputs = Vec::new();
            for value in values {
                if !super::routines::scalar(&value) {
                    return Err(SqlError::new("0A000", "unsupported dynamic SQL argument"));
                }
                inputs.push(bind::evaluate(&value, &[], &[], context)?);
            }
            let statement = format.render(&inputs, context)?;
            if !matches!(statement, Statement::CreateAs(..)) {
                return Err(SqlError::new("0A000", "expected dynamic CREATE TABLE AS"));
            }
            return Ok(Some(TableCall {
                commands: vec![statement],
                label: alias.clone().unwrap_or(bound.label),
                ty: super::Type::Void,
                value: super::Value::Text(String::new()),
                ddl: None,
                notice_loop: None,
            }));
        }
        if let Some(block) = parser::local_sql::compile(definition)? {
            let mut inputs = Vec::new();
            for value in values {
                if !super::routines::scalar(&value) {
                    return Err(SqlError::new("0A000", "unsupported local SQL argument"));
                }
                inputs.push((bind::evaluate(&value, &[], &[], context)?, value.ty));
            }
            let sig = definition.sql.as_ref().unwrap();
            let commands = if sig.strict && inputs.iter().any(|(v, _)| *v == super::Value::Null) {
                vec![]
            } else {
                block.instantiate(&inputs)?
            };
            return Ok(Some(TableCall {
                notice_loop: None,
                commands,
                label: alias.clone().unwrap_or(bound.label),
                ty: sig.result,
                value: super::Value::Null,
                ddl: None,
            }));
        }
        if let Some(block) = parser::function::index_ddl(definition)? {
            let block = block.resolve_index(registry, context.search_path)?;
            let value = if let Some(arg) = values.first() {
                if !super::routines::scalar(arg) {
                    return Err(SqlError::new("0A000", "unsupported DDL function argument"));
                }
                bind::evaluate(arg, &[], &[], context)?
            } else {
                super::Value::Text(String::new())
            };
            return Ok(Some(TableCall {
                notice_loop: None,
                commands: vec![block.statement()?],
                label: alias.clone().unwrap_or(bound.label),
                ty: bound.ty,
                value,
                ddl: Some(block),
            }));
        }
        let Some(block) = definition.ddl_block()? else {
            return Ok(None);
        };
        let mut null = false;
        for value in values {
            if !super::routines::scalar(&value) {
                return Err(SqlError::new("0A000", "unsupported DDL function argument"));
            }
            null |= bind::evaluate(&value, &[], &[], context)? == super::Value::Null;
        }
        let (commands, value) = if null && definition.sql.as_ref().is_some_and(|s| s.strict) {
            (Vec::new(), super::Value::Null)
        } else {
            (
                vec![block.statement().map_err(|e| block.with_context(e))?],
                super::Value::Bool(block.result),
            )
        };
        return Ok(Some(TableCall {
            notice_loop: None,
            commands,
            label: alias.clone().unwrap_or(bound.label),
            ty: super::Type::Bool,
            value,
            ddl: Some(block),
        }));
    }
    if !args.is_empty() || !matches!(expr.kind, parser::ExprKind::Call(..)) {
        return Ok(None);
    }
    let Some(oid) = registry.resolve_signature("public", name, &[]) else {
        return Ok(None);
    };
    let routine = &registry.definitions[&oid];
    if let Some(block) = parser::local_sql::notice_loop(routine)? {
        if catalog.contains_table(&block.table) {
            return Err(SqlError::new(
                "0A000",
                "persistent table conflicts with local SQL block",
            ));
        }
        return Ok(Some(TableCall {
            commands: block.commands,
            label: alias.clone().unwrap_or_else(|| name.clone()),
            ty: super::Type::Void,
            value: super::Value::Text(String::new()),
            ddl: None,
            notice_loop: Some(block.format),
        }));
    }
    if let Some((query, ty)) = routine.return_from()? {
        return Ok(Some(TableCall {
            notice_loop: None,
            commands: vec![Statement::Select(query)],
            label: alias.clone().unwrap_or_else(|| name.clone()),
            ty,
            value: super::Value::Null,
            ddl: None,
        }));
    }
    let commands = routine.table_commands(Some(catalog.enum_types()), context.search_path)?;
    Ok(commands.map(|commands| TableCall {
        notice_loop: None,
        commands,
        label: alias.clone().unwrap_or_else(|| name.clone()),
        ty: super::Type::Void,
        value: if routine.sql.as_ref().is_some_and(|sql| sql.plpgsql) {
            super::Value::Text(String::new())
        } else {
            super::Value::Null
        },
        ddl: None,
    }))
}

fn command_result(name: String, ty: super::Type, value: Option<super::Value>) -> Output {
    let mut result = Output::command("SELECT 1");
    result.is_query = true;
    result.columns.push(super::bind::Column {
        qualifier: None,
        name,
        ty,
    });
    if let Some(value) = value {
        result.rows.push(vec![value]);
    }
    result
}
