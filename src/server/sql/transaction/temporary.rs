use super::*;
use crate::sql::{
    parser::{Select, Source},
    relation::{RelationName, SearchPath},
};

pub(super) fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported temporary table operation")
}

#[derive(Default)]
struct Sources {
    local: bool,
    persistent: bool,
}

impl Sources {
    fn table(&mut self, session: &Session, name: &mut RelationName) {
        if session.is_temporary(name) {
            self.local = true;
            name.schema = None;
        } else {
            self.persistent = true;
        }
    }

    fn source(&mut self, session: &Session, source: &mut Source) {
        match source {
            Source::Sample(name, ..) | Source::Table(name, _) | Source::Only(name, _) => {
                self.table(session, name)
            }
            Source::Join(left, right, ..) | Source::Using(left, right, ..) => {
                self.source(session, left);
                self.source(session, right);
            }
            Source::Derived(select, ..) | Source::Recursive(select, ..) => {
                self.select(session, select)
            }
            _ => {}
        }
    }

    fn select(&mut self, session: &Session, select: &mut Select) {
        for source in &mut select.sources {
            self.source(session, source);
        }
        for sub in select
            .memberships
            .iter_mut()
            .chain(select.unions.iter_mut().map(|(_, q)| q))
        {
            self.select(session, sub);
        }
    }
}

pub(super) fn outside_role_scope() -> SqlError {
    SqlError::new("0A000", "statement is outside the supported SET ROLE scope")
}

impl Session {
    pub(super) fn switched_role(&self) -> Option<u32> {
        self.settings.active_role().filter(|oid| *oid != 10)
    }

    pub(super) async fn validate_role_scope(&self, statement: &Statement) -> Result<(), SqlError> {
        use Statement::*;
        let Some(role) = self.switched_role() else {
            return Ok(());
        };
        let superuser = if matches!(statement, Select(_) | CreateSchema(_) | Administration(..)) {
            match &self.ownership {
                Ownership::Explicit(tx) | Ownership::Implicit(tx) => {
                    tx.working.effective_role(Some(role))?.1
                }
                Ownership::Idle => self.lock().await?.catalog.effective_role(Some(role))?.1,
                Ownership::FailedExplicit => return Err(Self::aborted()),
            }
        } else {
            false
        };
        let owned = |n: &RelationName| {
            self.is_temporary(n)
                && self
                    .local_catalog()
                    .is_some_and(|c| c.owns_temporary(role, &n.name))
        };
        let simple_target = |name: &RelationName, columns: &Option<Vec<parser::InsertColumn>>| {
            !self.is_temporary(name)
                && name
                    .schema
                    .as_deref()
                    .is_none_or(|schema| schema == "public")
                && columns
                    .as_ref()
                    .is_none_or(|targets| targets.iter().all(|col| col.path.is_empty()))
        };
        let allowed = match statement {
            ReindexTable(name, false, _) | HashMaintenance(name, None) => {
                name.schema.as_deref() == Some("pg_toast")
            }
            ReindexScope(parser::ReindexScope::Schema(_), _) => true,
            Administration(
                crate::sql::parser::Administration::Large(..)
                | crate::sql::parser::Administration::Owner(..)
                | crate::sql::parser::Administration::RangeOwner(..)
                | crate::sql::parser::Administration::RangeUsage(..)
                | crate::sql::parser::Administration::Operator(_)
                | crate::sql::parser::Administration::CreateRole { .. }
                | crate::sql::parser::Administration::RoleCommand(_)
                | crate::sql::parser::Administration::DropRole(..)
                | crate::sql::parser::Administration::AlterRole(..)
                | crate::sql::parser::Administration::RenameRole(..),
                _,
            ) => true,
            Setting(_) | Begin(..) | Savepoint(_) | Release(_) | RollbackTo(_) | Analyze(_) => true,
            Call(name, args, _) => {
                name.public_visible()
                    && args
                        .iter()
                        .all(|arg| matches!(arg.kind, crate::sql::parser::ExprKind::Literal(..)))
            }
            CreateFunction(name, body, false) => {
                name.schema.as_deref().is_none_or(|s| s == "public")
                    && body.sql.as_ref().is_some_and(|s| {
                        s.plpgsql && s.result == crate::sql::types::Type::Void && s.args.is_empty()
                    })
                    && crate::sql::parser::function::empty_block(&body.source)?
            }
            CastDdl(ddl) => matches!(
                ddl.as_ref(),
                crate::sql::base::Ddl::Composite(..) | crate::sql::base::Ddl::DropType(_, false)
            ),
            CreateEnum(..)
            | CreateRange(..)
            | ChangeEnum(_, crate::sql::parser::EnumChange::Drop) => true,
            CreateSchema(_) | CreateSequence(..) | AlterDefault(..) | AlterSequenceOwner(..) => {
                true
            }
            Administration(crate::sql::parser::Administration::Schema(_), _) => superuser,
            Create(name, _, _, opts) => {
                (name.schema.as_deref() == Some("pg_temp")
                    || opts.parents.is_empty() && opts.like.is_empty())
                    && opts.parents.iter().all(owned)
                    && opts
                        .references
                        .iter()
                        .all(|r| !self.is_temporary(&r.parent) || owned(&r.parent))
                    && opts.like.iter().all(|item| owned(&item.source))
            }
            Drop(names, ..) => names.iter().all(|n| !self.is_temporary(n) || owned(n)),
            WriteRule(_, n, _) => !self.is_temporary(n),
            CreateIndex(_, n, ..) => !self.is_temporary(n) || owned(n),
            DropIndex(..) | DropView(..) | LockTable(..) => true,
            CreateView(_, q, _, false, _) => {
                let mut names = std::collections::BTreeSet::new();
                engine::collect_query_sources(q, &mut names)?;
                names
                    .into_iter()
                    .all(|n| n.catalog_visible() && n.name == "pg_class")
            }

            CreateAs(name, _, q, ..) => {
                name.schema
                    .as_deref()
                    .is_some_and(|s| !matches!(s, "public" | "pg_temp" | "pg_catalog"))
                    && q.simple_series()
            }
            InsertCte(producer, _, consumer) => {
                matches!(producer.as_ref(), Insert(name,columns,rows,returning,None,queries)
                    if simple_target(name, columns) && queries.is_empty()
                    && returning.iter().all(|column| matches!(column, parser::InsertReturn::Integer(_)))
                    && rows.iter().flatten().all(|e| matches!(e.kind, parser::ExprKind::Literal(..))))
                    && matches!(consumer.as_ref(),InsertSelect(name,columns,select,returning,None)
                    if simple_target(name, columns) && returning.is_empty()
                    && matches!(select.items.as_slice(), [parser::Item::Star(None)])
                    && matches!(select.sources.as_slice(), [Source::Working(_)])
                    && !select.distinct && select.filter.is_none() && select.group_by.is_empty()
                    && select.having.is_none() && select.order.is_empty()
                    && select.limit.is_none() && select.offset.is_none())
            }
            Insert(name, columns, rows, returning, None, queries)
                if simple_target(name, columns)
                    && queries.is_empty()
                    && returning
                        .iter()
                        .all(|column| matches!(column, parser::InsertReturn::Integer(_)))
                    && rows
                        .iter()
                        .flatten()
                        .all(|e| matches!(e.kind, parser::ExprKind::Literal(..))) =>
            {
                true
            }
            Insert(name, .., queries) => {
                if name.schema.is_some() && !self.is_temporary(name) {
                    let denied = match &self.ownership {
                        Ownership::Explicit(tx) | Ownership::Implicit(tx) => {
                            tx.working.scoped_insert_denied(name, role)
                        }
                        Ownership::Idle => {
                            self.lock().await?.catalog.scoped_insert_denied(name, role)
                        }
                        Ownership::FailedExplicit => return Err(Self::aborted()),
                    };
                    if denied {
                        return Err(SqlError::new(
                            "42501",
                            format!("permission denied for table {}", name.name),
                        ));
                    }
                }
                let mut names = std::collections::BTreeSet::new();
                for query in queries {
                    engine::collect_query_sources(query, &mut names)?;
                }
                owned(name) && names.into_iter().all(owned)
            }
            Select(query) => {
                let mut names = std::collections::BTreeSet::new();
                engine::collect_query_sources(query, &mut names)?;
                names.into_iter().all(|n| {
                    owned(n)
                        || (n.catalog_visible()
                            && (matches!(
                                n.name.as_str(),
                                "pg_largeobject_metadata"
                                    | "pg_class"
                                    | "pg_type"
                                    | "pg_enum"
                                    | "pg_namespace"
                                    | "pg_locks"
                            ) || superuser
                                && crate::sql::regclass::catalog_oid(&n.name).is_some()))
                })
            }
            _ => false,
        };
        if !allowed {
            return Err(outside_role_scope());
        }
        Ok(())
    }
    pub(super) fn local_catalog(&self) -> Option<&Catalog> {
        match &self.ownership {
            Ownership::Explicit(tx) | Ownership::Implicit(tx) => tx.temporary.as_deref(),
            _ => self.temporary.as_deref(),
        }
    }

    pub fn has_temporary_tables(&self) -> bool {
        self.local_catalog().is_some_and(|c| !c.tables_empty())
    }

    pub(super) fn mixed_drop(&self, statement: &Statement) -> bool {
        matches!(statement,Statement::Drop(names,..) if names.len()>1 && names.iter().any(|n|self.is_temporary(n)) && names.iter().any(|n|!self.is_temporary(n)))
    }

    pub(super) fn is_temporary(&self, name: &RelationName) -> bool {
        let catalog = self.local_catalog();
        match name.schema.as_deref() {
            Some("pg_temp") => true,
            None => catalog
                .as_ref()
                .is_some_and(|c| c.contains_table(&name.name) || c.has_view(&name.name)),
            _ => false,
        }
    }

    // Route the entire statement to one catalog. A cross-catalog operation
    // must never silently target a shadowed permanent relation.
    pub(super) fn local_cursor(&self, query: &mut Select) -> Result<bool, SqlError> {
        let mut sources = Sources::default();
        sources.select(self, query);
        if sources.local && sources.persistent {
            return Err(unsupported());
        }
        Ok(sources.local)
    }
    pub(super) fn uses_temporary(&self, statement: &mut Statement) -> Result<bool, SqlError> {
        use Statement::*;
        let mut sources = Sources::default();
        if let Select(q) = statement
            && q.sources.is_empty()
            && q.memberships.is_empty()
            && q.unions.is_empty()
            && matches!(self.settings.search_path(), "pg_temp" | "pg_temp, public")
            && self
                .local_catalog()
                .and_then(Catalog::temp_namespace)
                .is_none()
            && engine::resolves_schema(q)?
        {
            return Ok(true);
        }
        if let CastDdl(ddl) = statement
            && let super::super::base::Ddl::Composite(name, _)
            | super::super::base::Ddl::DropType(name, _) = ddl.as_mut()
            && name.schema.as_deref() == Some("pg_temp")
        {
            name.schema = None;
            return Ok(true);
        }
        match statement {
            Administration(parser::Administration::Operator(op), _)
                if op.schema.as_deref() == Some("pg_temp") =>
            {
                op.schema = None;
                return Ok(true);
            }
            Administration(
                parser::Administration::CreateDomain(name, super::super::Type::Text, ..)
                | parser::Administration::DropDomain(name, _),
                _,
            ) if name.schema.as_deref() == Some("pg_temp") => {
                name.schema = None;
                return Ok(true);
            }
            Select(query)
                if query.sources.is_empty()
                    && query.memberships.is_empty()
                    && query.unions.is_empty()
                    && query.items.len() == 1 =>
            {
                if let parser::Item::Expr(expr, _) = &mut query.items[0] {
                    let local = self.local_catalog().map(Catalog::enum_types);
                    match &mut expr.kind {
                        parser::ExprKind::Binary(op, ..) if op.starts_with("pg_temp.") => {
                            return Ok(true);
                        }
                        parser::ExprKind::Cast(_, ty, ..)
                            if local.is_some_and(|r| local_type(r, *ty)) =>
                        {
                            return Ok(true);
                        }
                        parser::ExprKind::RoutineCall(name, args)
                            if name.schema.as_deref() == Some("pg_temp") =>
                        {
                            if args.len() == 1
                                && let Some(domain) = local.and_then(|r| {
                                    r.resolve(None, &name.name).and_then(|id| r.domain(id))
                                })
                            {
                                expr.kind = parser::ExprKind::Cast(
                                    Box::new(args.remove(0)),
                                    super::super::Type::Domain(domain),
                                    None,
                                    Some(name.name.clone()),
                                );
                            }
                            return Ok(true);
                        }
                        _ => {}
                    }
                }
            }
            CreateFunction(name, body, _) if name.schema.as_deref() == Some("pg_temp") => {
                if !body
                    .sql
                    .as_ref()
                    .is_some_and(|sig| !sig.procedure && !sig.plpgsql)
                {
                    return Err(unsupported());
                }
                return Ok(true);
            }
            DropRoutine(_, targets)
                if targets
                    .iter()
                    .any(|t| t.name.schema.as_deref() == Some("pg_temp")) =>
            {
                if targets
                    .iter()
                    .any(|t| t.name.schema.as_deref() != Some("pg_temp"))
                {
                    return Err(unsupported());
                }
                return Ok(true);
            }
            Create(name, _, _, options) => {
                let temporary = name.schema.as_deref() == Some("pg_temp");
                for clause in &mut options.like {
                    let local = self.is_temporary(&clause.source);
                    if temporary
                        && !local
                        && self
                            .command_context()
                            .search_path
                            .public_visible(clause.source.schema.as_deref())
                    {
                        if clause.defaults
                            || clause.generated
                            || clause.identity
                            || clause.indexes
                            || clause.comments
                        {
                            return Err(unsupported());
                        }
                        // Mark the public source before unqualifying local names.
                        clause.source.schema = Some("public".into());
                    } else if temporary != local {
                        return Err(unsupported());
                    } else if temporary {
                        clause.source.schema = None;
                    }
                }
                for reference in &mut options.references {
                    let parent = &mut reference.parent;
                    let local = self.is_temporary(parent)
                        || (temporary && parent.schema.is_none() && parent.name == name.name);
                    if temporary != local {
                        return Err(unsupported());
                    }
                    if temporary {
                        parent.schema = None;
                    }
                }
                for parent in &mut options.parents {
                    if self.is_temporary(parent) != temporary {
                        if options.bound_position.is_some() {
                            let (child, owner) = if temporary {
                                ("temporary", "permanent")
                            } else {
                                ("permanent", "temporary")
                            };
                            return Err(SqlError::new(
                                "42809",
                                format!(
                                    r#"cannot create a {child} relation as partition of {owner} relation "{}""#,
                                    parent.name
                                ),
                            ));
                        }
                        return Err(unsupported());
                    }
                    if temporary {
                        parent.schema = None;
                    }
                }
                if name.schema.as_deref() != Some("pg_temp") {
                    return Ok(false);
                }
                if options.space.is_some() {
                    return Err(unsupported());
                }
                name.schema = None;
                return Ok(true);
            }
            CreateSequence(name, _) if name.schema.as_deref() == Some("pg_temp") => {
                name.schema = None;
                return Ok(true);
            }
            DropSequence(name)
                if name.schema.as_deref() == Some("pg_temp")
                    || name.schema.is_none()
                        && self
                            .local_catalog()
                            .is_some_and(|c| c.has_temp_relation(&name.name)) =>
            {
                name.schema = None;
                return Ok(true);
            }
            Drop(names, ..) | Truncate(names, _) => {
                for name in names {
                    sources.table(self, name);
                }
            }
            Insert(name, .., queries) => {
                sources.table(self, name);
                for query in queries {
                    sources.select(self, query);
                }
            }
            Vacuum(Some(name), ..) | Analyze(Some(name)) => sources.table(self, name),
            LockRows(query) => sources.select(self, query),
            Explain(query, ..) | Select(query) => sources.select(self, query),
            InsertSelect(name, _, query, ..) => {
                sources.table(self, name);
                sources.select(self, query);
            }
            Mutation(name, _, _, scope, queries) => {
                sources.table(self, name);
                if let Some(from) = &mut scope.from {
                    sources.source(self, from);
                }
                for query in queries {
                    sources.select(self, query);
                }
            }
            CreateAs(name, _, query, ..) => {
                sources.select(self, query);
                if name.schema.as_deref() == Some("pg_temp") {
                    if sources.local && sources.persistent {
                        return Err(unsupported());
                    }
                    // Preserve the target qualifier until execution when we need a shared snapshot.
                    if sources.local {
                        name.schema = None;
                    }
                    return Ok(true);
                }
                if sources.local {
                    return Err(unsupported());
                }
            }
            DropView(name, ..) => sources.table(self, name),
            CreateView(name, query, ..) => {
                sources.select(self, query);
                if name.schema.as_deref() == Some("pg_temp") {
                    if sources.persistent && sources.local {
                        return Err(unsupported());
                    }
                    name.schema = None;
                    return Ok(true);
                }
                if sources.local {
                    return Err(unsupported());
                }
            }
            Administration(crate::sql::parser::Administration::RoleCommand(command), _) => {
                use crate::sql::parser::RoleCommand;
                if let RoleCommand::AddColumn(name, ..) = command.as_mut()
                    && self.is_temporary(name)
                {
                    name.schema = None;
                    return Ok(true);
                }
                if matches!(command.as_ref(), RoleCommand::RenameTable(name, ..)
                | RoleCommand::RenameColumn(name, ..) if self.is_temporary(name))
                {
                    return Err(unsupported());
                }
            }
            DropIndex(names, _) => {
                let mut local = 0;
                for name in names.iter_mut() {
                    if name.schema.as_deref() == Some("pg_temp")
                        || name.schema.is_none()
                            && self
                                .local_catalog()
                                .is_some_and(|c| c.has_temp_relation(&name.name))
                    {
                        name.schema = None;
                        local += 1;
                    }
                }
                if local != 0 && local != names.len() {
                    return Err(unsupported());
                }
                return Ok(local != 0);
            }
            ReindexScope(parser::ReindexScope::Schema(name), _)
                if self
                    .local_catalog()
                    .and_then(Catalog::temp_namespace)
                    .is_some_and(|id| *name == format!("pg_temp_{id}")) =>
            {
                let actor = self.command_context().role_oid.unwrap_or(10);
                if actor != 10 {
                    return Err(SqlError::new(
                        "42501",
                        format!("must be owner of schema {name}"),
                    ));
                }
                return Ok(true);
            }
            ReindexTable(name, _, _)
            | ReindexIndex(name)
            | HashMaintenance(name, None)
            | CommentIndex(name, _)
                if name.schema.as_deref() == Some("pg_temp")
                    || name.schema.is_none()
                        && self
                            .local_catalog()
                            .is_some_and(|c| c.has_temp_relation(&name.name)) =>
            {
                name.schema = None;
                return Ok(true);
            }
            Statistics(_, Some(def)) if self.is_temporary(&def.0) => return Err(unsupported()),
            CreateIndex(_, name, ..) => sources.table(self, name),
            AddPrimaryKey(name, ..) | DropConstraint(name, ..) | AddKey(name, ..) => {
                sources.table(self, name)
            }
            Rewrite(name, Some(_))
            | ClusterMark(name, _)
            | ChangeColumn(name, _, None, _, None)
            | ColumnStorage(name, ..)
            | SetAccessMethod(name, ..)
            | StorageOptions(name, ..)
                if self.is_temporary(name) =>
            {
                name.schema = None;
                return Ok(true);
            }
            WriteRule(_, _, Some(rule))
                if rule.insert().is_some_and(|a| self.is_temporary(&a.target)) =>
            {
                return Err(unsupported());
            }
            AddCheck(name, ..)
            | ChangeColumn(name, ..)
            | CommentRelation(name, ..)
            | NullConstraint(name, ..)
            | SetPersistence(name, ..)
            | ReplicaIdentity(name, ..)
            | AlterNotNull(name, ..)
            | AlterDefault(name, ..)
            | CreateTrigger(_, name, ..)
            | WriteRule(_, name, _)
            | DropTrigger(_, name)
            | AlterSequenceOwner(_, Some((name, _)))
            | Rewrite(name, _)
            | LockTable(name, ..)
            | CopyFrom(name, ..)
                if self.is_temporary(name) =>
            {
                return Err(unsupported());
            }
            AddForeignKey(a, _, _, b, ..) if self.is_temporary(a) || self.is_temporary(b) => {
                return Err(unsupported());
            }
            _ => {}
        }
        if sources.local && sources.persistent {
            let Select(query) = statement else {
                return Err(unsupported());
            };
            let (a, b) = match (query.sources.as_mut_slice(), query.unions.as_mut_slice()) {
                ([Source::Join(left, right, ..)], []) => match (&mut **left, &mut **right) {
                    (Source::Table(a, _), Source::Table(b, _)) => (a, b),
                    _ => return Err(unsupported()),
                },
                ([Source::Table(a, _)], [(_, arm)])
                    if arm.memberships.is_empty() && arm.unions.is_empty() =>
                {
                    let [Source::Table(b, _)] = arm.sources.as_mut_slice() else {
                        return Err(unsupported());
                    };
                    (a, b)
                }
                _ => return Err(unsupported()),
            };
            if !query.memberships.is_empty()
                || a.name == b.name
                || self.is_temporary(a) == self.is_temporary(b)
                || [&*a, &*b].iter().any(|n| {
                    n.schema.is_some()
                        && self
                            .local_catalog()
                            .is_some_and(|c| c.contains_table(&n.name))
                })
            {
                return Err(unsupported());
            }
            let shared = if self.is_temporary(a) { b } else { a };
            if shared.schema.is_none()
                && self.evaluation_context().search_path == SearchPath::Public
            {
                shared.schema = Some("public".into());
            }
            if shared.schema.as_deref() != Some("public") {
                return Err(unsupported());
            }
        }
        Ok(sources.local)
    }

    fn shared_read_input<'a>(&self, statement: &'a Statement) -> Option<&'a RelationName> {
        let Statement::Select(query) = statement else {
            return None;
        };
        let (a, b) = match (query.sources.as_slice(), query.unions.as_slice()) {
            ([Source::Join(left, right, ..)], []) => match (&**left, &**right) {
                (Source::Table(a, _), Source::Table(b, _)) => (a, b),
                _ => return None,
            },
            ([Source::Table(a, _)], [(_, arm)]) => {
                let [Source::Table(b, _)] = arm.sources.as_slice() else {
                    return None;
                };
                (a, b)
            }
            _ => return None,
        };
        [a, b]
            .into_iter()
            .find(|n| n.schema.as_deref() == Some("public") && !self.is_temporary(n))
    }

    pub(super) fn execute_temporary_copy(
        &mut self,
        plan: engine::PreparedInsert,
        rows: Vec<Vec<Option<String>>>,
    ) -> Result<Output, SqlError> {
        let mut context = self.command_context();
        context.search_path = SearchPath::Public;
        let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership else {
            return Err(Self::aborted());
        };
        let base = tx.temporary.as_mut().ok_or_else(unsupported)?;
        let mut staged = base.clone();
        let target = plan.copy_target().to_owned();
        let result = staged.with_public_ranges(&tx.working, |catalog| {
            let plan = plan.with_copy_rows_with_context(rows, catalog, context)?;
            plan.execute_with_context(
                catalog,
                &[],
                crate::sql::EvaluationContext {
                    txid: Some(&tx.identity),
                    ..context
                },
            )
        });
        let messages = tx.identity.take_notices();
        if self.settings.allows_notice() {
            self.notices.extend(messages);
        }
        let output = match result {
            Ok(output) => output,
            Err(error) => {
                base.merge_sequence_state(&staged);
                base.restore_headers(&staged, false);
                return Err(error);
            }
        };
        staged.temp_command(Some(base), Some(&target))?;
        context.check_timeout()?;
        *base = staged;
        tx.executed = true;
        tx.accessed_temp = true;
        Ok(output)
    }

    pub(super) async fn execute_temporary(
        &mut self,
        mut statement: Statement,
    ) -> Result<Output, SqlError> {
        // CONCURRENTLY still rejects explicit transactions in maintenance().
        // Once inside this session's private catalog there are no other
        // readers and the ordinary rebuild retains the index OID.
        statement = match statement {
            Statement::ReindexTable(name, true, verbose) => {
                Statement::ReindexTable(name, false, verbose)
            }
            Statement::ReindexIndex(name) => Statement::HashMaintenance(name, None),
            other => other,
        };
        let shared = self.shared_read_input(&statement);
        let path = self.settings.search_path().to_owned();
        let mut context = self.command_context();
        context.search_path = SearchPath::Public;
        let encoding = self.client_encoding();
        let idle = matches!(self.ownership, Ownership::Idle);
        let mut idle_guard = if idle { Some(self.lock().await?) } else { None };
        let (slot, db, snapshot) = match &mut self.ownership {
            Ownership::Idle => (
                &mut self.temporary,
                idle_guard.as_deref_mut().expect("idle command"),
                None,
            ),
            Ownership::Explicit(tx) | Ownership::Implicit(tx) => {
                tx.committed.available()?;
                tx.executed = true;
                tx.accessed_temp = true;
                (&mut tx.temporary, &mut *tx.committed, Some(&tx.working))
            }
            Ownership::FailedExplicit => return Err(Self::aborted()),
        };
        let mut working = slot.clone().unwrap_or_default();
        let allocating = working.temp_namespace().is_none()
            || matches!(
                statement,
                Statement::Create(..)
                    | Statement::CreateFunction(..)
                    | Statement::CastDdl(..)
                    | Statement::Administration(parser::Administration::Operator(_), _)
                    | Statement::Administration(parser::Administration::CreateDomain(..), _)
                    | Statement::CreateSequence(..)
                    | Statement::ReindexTable(..)
                    | Statement::ReindexScope(..)
                    | Statement::HashMaintenance(_, None)
                    | Statement::CreateView(..)
                    | Statement::AddKey(..)
                    | Statement::AddPrimaryKey(..)
                    | Statement::CreateIndex(..)
                    | Statement::CreateAs(..)
                    | Statement::ColumnStorage(..)
                    | Statement::SetAccessMethod(..)
                    | Statement::StorageOptions(..)
            );
        let on_commit = match &statement {
            Statement::CreateAs(name, _, _, options, _) if !options.explain => {
                options.on_commit.map(|action| (name.name.clone(), action))
            }
            Statement::Create(name, _, _, options) => {
                options.on_commit.map(|action| (name.name.clone(), action))
            }
            _ => None,
        };
        working.start_temporary(&db.catalog)?;
        let context = super::super::EvaluationContext {
            temp_namespace: working.temp_namespace().unwrap_or_default(),
            path_text: Some(&path),
            ..context
        };
        if let Some(shared) = shared {
            working.include_join_table(snapshot.unwrap_or(&db.catalog), shared)?;
            let output = working
                .with_public_ranges(snapshot.unwrap_or(&db.catalog), |catalog| {
                    engine::execute_from(statement, catalog, context, &mut Vec::new(), None)
                })?;
            crate::sql::encoding::check_output(&output, encoding, context)?;
            context.check_timeout()?;
            return Ok(output);
        }
        let public = snapshot.unwrap_or(&db.catalog);
        let borrowed = working.borrow_view_inputs(public, &statement, context.role_oid)?;
        let source = match &mut statement {
            Statement::Create(..) => Some(public),
            Statement::CreateAs(name, ..) if name.schema.as_deref() == Some("pg_temp") => {
                name.schema = None;
                Some(snapshot.unwrap_or(&db.catalog))
            }
            _ => None,
        };
        let command = match &statement {
            Statement::CreateAs(name, ..)
            | Statement::Insert(name, ..)
            | Statement::InsertSelect(name, ..)
            | Statement::Mutation(name, ..) => Some(Some(name.name.clone())),
            Statement::LockRows(_) => Some(None),
            _ => None,
        };
        if command.is_some() {
            self.settings.initialize_local_buffers();
        }
        let mut messages = Vec::new();
        let result = working.with_public_ranges(public, |catalog| {
            if matches!(
                statement,
                Statement::ReindexScope(parser::ReindexScope::Schema(_), _)
            ) {
                // The temporary catalog stores names unqualified. Reuse its
                // ordinary index maintenance and publish the staged copy once.
                for target in catalog.reindex_targets("public")? {
                    catalog.reindex_table(target, false, false, context, &mut messages)?;
                }
                return Ok(Output::command("REINDEX"));
            }
            engine::execute_from(statement, catalog, context, &mut messages, source)
        });
        working.release_view_inputs(borrowed);
        let output = match result {
            Ok(output) => output,
            Err(error) => {
                if command.is_some() {
                    if let Some(base) = slot.as_mut() {
                        base.merge_sequence_state(&working);
                        base.restore_headers(&working, idle);
                    }
                }
                return Err(error);
            }
        };
        if let Some(target) = command {
            working.temp_command(slot.as_deref(), target.as_deref())?
        }
        crate::sql::encoding::check_output(&output, encoding, context)?;
        context.check_timeout()?;
        working.update_temporary(context.role_oid.unwrap_or(10), on_commit);
        if idle {
            working.finish_temporary()?;
        }
        // Only advance the shared OID counter. Temporary definitions and data
        // never enter the database catalog, checkpoint, or WAL.
        if allocating {
            let mut reserved = db.catalog.clone();
            reserved.merge_relation_allocator(&working);
            db.publish(reserved)?;
        }
        // The namespace outlives its last table until the session ends.
        *slot = Some(working);
        if self.settings.allows_notice() {
            self.notices.extend(messages)
        }
        Ok(output)
    }

    pub(super) async fn role_setting(
        &mut self,
        command: &crate::sql::settings::SettingsCommand,
    ) -> Result<bool, SqlError> {
        use crate::sql::settings::SettingsCommand::*;
        let (key, value) = match command {
            Set { name, value, .. }
                if matches!(name.as_str(), "role" | "session_authorization") =>
            {
                (name, value.as_deref())
            }
            Reset { name: Some(name) }
                if matches!(name.as_str(), "role" | "session_authorization") =>
            {
                (name, None)
            }
            _ => return Ok(false),
        };
        let role = if let Some(name) = value {
            let actor = if key == "role" {
                self.settings.authorized()
            } else {
                None
            };
            let id = match &self.ownership {
                Ownership::Explicit(tx) | Ownership::Implicit(tx) => {
                    tx.working.switch_role(&self.user, actor, name)?
                }
                Ownership::Idle => self
                    .lock()
                    .await?
                    .catalog
                    .switch_role(&self.user, actor, name)?,
                Ownership::FailedExplicit => return Err(Self::aborted()),
            };
            Some((name.to_owned(), id))
        } else {
            None
        };
        if key == "role" {
            self.settings.set_role(role)
        } else {
            self.settings.authorize(role)
        }
        Ok(true)
    }
}

pub(super) fn local_type(registry: &crate::sql::enums::Registry, ty: crate::sql::Type) -> bool {
    match ty {
        crate::sql::Type::Domain(d) => registry.domain(d.oid() as u32) == Some(d),
        crate::sql::Type::Composite(id) => registry.base.composites.contains_key(&id),
        _ => false,
    }
}
