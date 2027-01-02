use super::*;
use crate::sql::parser::{Administration, CursorCommand, Materialize};

const PREFIX: char = '\u{1f}';
pub(super) fn unpack(key: &str) -> Option<(u32, &str)> {
    let (oid, relation) = key.strip_prefix(PREFIX)?.split_once(':')?;
    Some((u32::from_str_radix(oid, 16).ok()?, relation))
}
fn custom(schema: &str) -> bool {
    !matches!(
        schema,
        "public" | "pg_temp" | "pg_catalog" | "information_schema" | "\"$user\"" | "\"\"" | ""
    )
}
impl Catalog {
    // These ALTER commands only support public heaps. Check the live path
    // at execution time so a prepared command cannot bypass a new shadow.
    pub(super) fn require_public_alter_target(
        &self,
        name: &RelationName,
        context: EvaluationContext,
        kind: &str,
    ) -> Result<()> {
        let unsupported = || SqlError::new("0A000", "ALTER TABLE requires a public heap");
        if name
            .schema
            .as_deref()
            .is_some_and(|schema| custom(schema) && self.namespaces.oid(schema).is_some())
        {
            return Err(unsupported());
        }
        require_writable_with_path(name, context.search_path, kind)?;
        if name.schema.is_some() {
            return Ok(());
        }
        for schema in context
            .path_text
            .unwrap_or("public")
            .split(',')
            .map(str::trim)
        {
            if schema == "public" {
                return Ok(());
            }
            if !custom(schema) || self.namespaces.oid(schema).is_none() {
                continue;
            }
            // Legacy tables and series CTAS have separate storage and do
            // not appear in the ordinary relation OID map.
            let scoped = &self.namespaces.scoped;
            if scoped.contains_key(&format!("{schema}\0{}", name.name))
                || scoped
                    .get(schema)
                    .is_some_and(|entry| entry.name == name.name)
                || self
                    .relation_oids
                    .contains_key(&self.schema_relation(schema, &name.name)?)
            {
                return Err(unsupported());
            }
        }
        Err(SqlError::new(
            "42P01",
            format!("{kind} \"{name}\" does not exist"),
        ))
    }

    pub(in crate::sql) fn schema_relation(&self, schema: &str, relation: &str) -> Result<String> {
        if schema == "public" {
            return Ok(relation.into());
        }
        let oid = self
            .namespaces
            .oid(schema)
            .ok_or_else(|| SqlError::new("3F000", format!("schema \"{schema}\" does not exist")))?;
        let key = format!("{PREFIX}{oid:x}:{relation}");
        if key.len() > 63 {
            return Err(limit("qualified relation name exceeds supported width"));
        }
        Ok(key)
    }
    pub(in crate::sql) fn scope_statement(&self, stmt: &mut Statement, path: &str) -> Result<()> {
        let path = path.split(',').map(str::trim).collect::<Vec<_>>();
        let scoped = Scope {
            catalog: self,
            path: &path,
        };
        scoped.statement(stmt)
    }
}

struct Scope<'a> {
    catalog: &'a Catalog,
    path: &'a [&'a str],
}
impl Scope<'_> {
    fn check_type_conflict(&self, schema: &str, name: &str, create: bool) -> Result<()> {
        if create
            && (self
                .catalog
                .enum_types()
                .multirange_in(Some(schema), name)
                .is_some()
                || self
                    .catalog
                    .enum_types()
                    .resolve(Some(schema), name)
                    .is_some())
        {
            return Err(SqlError::new(
                "42710",
                format!(r#"type "{name}" already exists"#),
            ));
        }
        Ok(())
    }

    fn relation(&self, n: &mut RelationName, create: bool) -> Result<bool> {
        // Catalog names win unqualified lookup. A qualified reference may
        // instead name the separately stored heap in the public schema.
        if !create && n.schema.as_deref() == Some("public") {
            let key = format!("{PREFIX}{:x}:{}", 2200, n.name);
            if self.catalog.relation_oids.contains_key(&key) {
                n.name = key;
                return Ok(true);
            }
        }
        if let Some(schema) = n.schema.as_deref() {
            if !custom(schema)
                || self
                    .catalog
                    .namespaces
                    .scoped
                    .contains_key(&format!("{schema}\0{}", n.name))
                || self
                    .catalog
                    .namespaces
                    .scoped
                    .get(schema)
                    .is_some_and(|old| old.name == n.name)
            {
                return Ok(false);
            }
            if self.catalog.namespaces.oid(schema).is_none() && !create {
                return Ok(false);
            }
            self.check_type_conflict(schema, &n.name, create)?;
            n.name = self.catalog.schema_relation(schema, &n.name)?;
            n.schema = Some("public".into());
            return Ok(true);
        }
        // Public-first lookup needs an explicit schema before the session
        // routes unqualified references to an equally named temporary heap.
        if self.path == ["public", "pg_temp"]
            && !create
            && self.catalog.relation_oids.contains_key(&n.name)
        {
            n.schema = Some("public".into());
            return Ok(false);
        }
        if matches!(self.path, ["pg_temp", "public"] | ["pg_temp"]) && create {
            n.schema = Some("pg_temp".into());
            return Ok(false);
        }
        if !self.path.iter().any(|s| custom(s)) {
            return Ok(false);
        }
        // Session-local catalog snapshots have no persistent relation OID.
        if !create
            && (system_catalogs::is_reserved(&n.name)
                || matches!(n.name.as_str(), "pg_locks" | "pg_prepared_statements"))
        {
            return Ok(false);
        }
        let mut first = None;
        for &schema in self.path {
            if schema != "public" && !custom(schema)
                || self.catalog.namespaces.oid(schema).is_none()
            {
                continue;
            }
            self.check_type_conflict(schema, &n.name, create)?;
            let key = self.catalog.schema_relation(schema, &n.name)?;
            first.get_or_insert(key.clone());
            if create || self.catalog.relation_oids.contains_key(&key) {
                n.name = key;
                return Ok(schema != "public");
            }
        }
        if self.path.contains(&"public") {
            return Ok(false);
        }
        let Some(key) = first else {
            return Err(if create {
                SqlError::new("3F000", "no schema has been selected to create in")
            } else {
                SqlError::new("42P01", format!("relation \"{n}\" does not exist"))
            });
        };
        n.name = key;
        Ok(true)
    }
    fn source(&self, src: &mut Source) -> Result<()> {
        match src {
            Source::Sample(n, alias, ..) | Source::Table(n, alias) | Source::Only(n, alias) => {
                let raw = n.name.clone();
                if self.relation(n, false)? && alias.is_none() {
                    *alias = Some(raw)
                }
            }
            Source::Join(a, b, ..) | Source::Using(a, b, ..) => {
                self.source(a)?;
                self.source(b)?;
            }
            Source::Derived(q, ..) | Source::Recursive(q, ..) => self.select(q)?,
            _ => {}
        }
        Ok(())
    }
    // Sequence arguments are regclass inputs. Resolve an unqualified literal
    // in the same order as a FROM relation, including shadowing by tables.
    fn sequence_argument(&self, arg: &mut Expr) -> Result<()> {
        use crate::sql::parser::ExprKind;
        let expr = match &mut arg.kind {
            ExprKind::Cast(inner, Type::Regclass, ..) => inner,
            _ => arg,
        };
        let ExprKind::Literal(Value::Text(text), Type::Unknown) = &mut expr.kind else {
            return Ok(());
        };
        let Ok(mut name) = crate::sql::parser::parse_relation_name(text) else {
            return Ok(());
        };
        if name.schema.is_none() && self.relation(&mut name, false)? {
            // An unresolved scoped key means the path excludes public.
            // Do not let the subsequent regclass conversion fall back to it.
            let oid = self.catalog.relation_oids.get(&name.name).ok_or_else(|| {
                SqlError::new("42P01", format!("relation \"{text}\" does not exist"))
                    .at(expr.position)
            })?;
            expr.kind = ExprKind::Literal(Value::Relation(*oid), Type::Regclass);
        }
        Ok(())
    }
    fn select(&self, q: &mut Select) -> Result<()> {
        if self.path.iter().any(|s| custom(s)) {
            for item in &mut q.items {
                if let Item::Expr(expr, _) = item {
                    view_query::expressions(expr, &mut |expr| {
                        if let crate::sql::parser::ExprKind::Call(name, args) = &mut expr.kind {
                            if crate::sql::sequence::call::function(name).is_some() {
                                if let Some(arg) = args.first_mut() {
                                    self.sequence_argument(arg)?;
                                }
                            }
                            if let Some(&schema) = self
                                .path
                                .iter()
                                .find(|s| self.catalog.routines.named(s, name).next().is_some())
                            {
                                expr.kind = crate::sql::parser::ExprKind::RoutineCall(
                                    RelationName::new(Some(schema.into()), name.clone()),
                                    std::mem::take(args),
                                );
                            }
                        }
                        Ok(())
                    })?;
                }
            }
        }
        for src in &mut q.sources {
            self.source(src)?;
        }
        for sub in q
            .memberships
            .iter_mut()
            .chain(q.unions.iter_mut().map(|(_, q)| q))
        {
            self.select(sub)?;
        }
        Ok(())
    }
    fn statement(&self, s: &mut Statement) -> Result<()> {
        match s {
            Statement::ExplainInsert(inner, _) | Statement::ConditionalDrop(inner, _) => {
                self.statement(inner)?
            }
            Statement::Select(q) | Statement::Explain(q, ..) => self.select(q)?,
            Statement::LockRows(q) => self.select(q)?,
            Statement::Cursor(c) => {
                if let CursorCommand::Declare(_, q, _) = c.as_mut() {
                    self.select(q)?
                }
            }
            Statement::DropRoutine(_, functions) if self.path.iter().any(|s| custom(s)) => {
                if let Some(&schema) = self
                    .path
                    .iter()
                    .find(|s| self.catalog.namespaces.oid(s).is_some())
                {
                    for target in functions {
                        target.name.schema.get_or_insert_with(|| schema.into());
                    }
                }
            }
            Statement::CreateFunction(n, ..) | Statement::Call(n, ..)
                if n.schema.is_none() && self.path.iter().any(|s| custom(s)) =>
            {
                if let Some(&schema) = self
                    .path
                    .iter()
                    .find(|s| self.catalog.namespaces.oid(s).is_some())
                {
                    n.schema = Some(schema.into());
                }
            }
            Statement::CreateSequence(n, _) => {
                self.relation(n, true)?;
            }
            Statement::DropSequence(n) => {
                if self.relation(n, false)? {
                    n.schema = Some("public".into());
                }
            }
            Statement::Create(n, _, _, opts) => {
                self.relation(n, true)?;
                if n.public_visible()
                    && system_catalogs::is_reserved(&n.name)
                    && (n.schema.is_some() || self.path.contains(&"public"))
                {
                    self.check_type_conflict("public", &n.name, true)?;
                    n.name = format!("{PREFIX}{:x}:{}", 2200, n.name);
                }
                for parent in &mut opts.parents {
                    self.relation(parent, false)?;
                }
                for clause in &mut opts.like {
                    // Temporary LIKE sources resolve in the session catalog.
                    if n.schema.as_deref() == Some("pg_temp") {
                        continue;
                    }
                    let original = clause.source.clone();
                    if self.relation(&mut clause.source, false)? {
                        if !self.catalog.relation_oids.contains_key(&clause.source.name) {
                            return Err(SqlError::new(
                                "42P01",
                                format!("relation \"{original}\" does not exist"),
                            )
                            .at(clause.position));
                        }
                        clause.source.schema = Some("public".into());
                    }
                }
            }
            Statement::CreateView(n, q, ..) => {
                self.relation(n, true)?;
                self.select(q)?;
            }
            Statement::CreateAs(n, _, q, ..) => {
                // Series CTAS keeps per-table ownership and default privileges in ScopedTable.
                if !q.simple_series() || !n.schema.as_deref().is_some_and(custom) {
                    self.relation(n, true)?;
                }
                self.select(q)?;
            }
            Statement::Materialized(n, cmd) => {
                self.relation(n, matches!(cmd, Materialize::Create(..)))?;
                if let Materialize::Create(q, ..) = cmd {
                    self.select(q)?;
                }
            }
            Statement::InsertSelect(n, _, q, ..) => {
                self.relation(n, false)?;
                self.select(q)?;
            }
            Statement::Insert(n, .., queries) => {
                self.relation(n, false)?;
                for query in queries {
                    self.select(query)?;
                }
            }
            Statement::ReindexTable(n, _, _) | Statement::ReindexIndex(n)
                if n.schema.as_deref() == Some("pg_toast") => {}
            Statement::Mutation(n, ..)
            | Statement::DropView(n, ..)
            | Statement::ChangeColumn(n, ..)
            | Statement::NullConstraint(n, ..)
            | Statement::SetAccessMethod(n, ..)
            | Statement::SetPersistence(n, ..)
            | Statement::ClusterMark(n, ..)
            | Statement::ReplicaIdentity(n, ..)
            | Statement::AlterNotNull(n, ..)
            | Statement::AlterDefault(n, ..)
            | Statement::LockTable(n, ..)
            | Statement::GrantSelect(n, ..)
            | Statement::ReindexTable(n, ..)
            | Statement::ReindexIndex(n)
            | Statement::Vacuum(Some(n), ..)
            | Statement::Analyze(Some(n))
            | Statement::CommentConstraint(n, ..)
            | Statement::CommentIndex(n, _) => {
                self.relation(n, false)?;
            }
            Statement::DropIndex(names, _) => {
                for n in names {
                    self.relation(n, false)?;
                }
            }
            Statement::DetachPartition(parent, child)
            | Statement::AttachPartition(parent, child, _)
            | Statement::AttachIndex(parent, child) => {
                self.relation(parent, false)?;
                self.relation(child, false)?;
            }
            Statement::Rewrite(n, index) => {
                if self.relation(n, false)? {
                    if let (Some(index), Some((oid, _))) = (index, unpack(&n.name)) {
                        *index = format!("{PREFIX}{oid:x}:{index}");
                    }
                }
            }
            Statement::CreateIndex(name, n, _, kind, ..) => {
                if let crate::sql::parser::IndexKind::Ordinary { expressions, .. } = kind {
                    for (_, sql) in expressions {
                        if let crate::sql::parser::ExprKind::Call(name, _) =
                            crate::sql::parser::stored_expression(sql)?.kind
                        {
                            if let Some(schema) = self
                                .path
                                .iter()
                                .find(|s| self.catalog.routines.named(s, &name).next().is_some())
                            {
                                *sql = format!("{}.{sql}", crate::sql::regclass::quote(schema));
                            }
                        }
                    }
                }
                if self.relation(n, false)? {
                    if let (Some(name), Some((oid, _))) = (name, unpack(&n.name)) {
                        *name = format!("{PREFIX}{oid:x}:{name}")
                    }
                }
            }
            Statement::Drop(names, ..) | Statement::Truncate(names, _) => {
                for n in names {
                    self.relation(n, false)?;
                }
            }
            Statement::Administration(Administration::RoleCommand(cmd), _) => {
                if let crate::sql::parser::RoleCommand::AddColumn(name, ..) = cmd.as_mut() {
                    let mut scoped = name.clone();
                    if self.relation(&mut scoped, false)?
                        && self.catalog.tables.contains_key(&scoped.name)
                    {
                        scoped.schema = Some("public".into());
                        *name = scoped;
                    }
                }
                if let crate::sql::parser::RoleCommand::TableGrant(g) = cmd.as_mut() {
                    self.relation(&mut g.name, false)?;
                }
            }
            Statement::Administration(Administration::Grant(g), _) => {
                if let crate::sql::operator::Target::Update(n) = &mut g.object {
                    self.relation(n, false)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Catalog {
    fn guard_type_dependents(&self, ids: &BTreeSet<u32>) -> Result<()> {
        let depends = |ty: Type| ids.contains(&(ty.oid() as u32));
        let blocked = || SqlError::new("2BP01", "schema types have external dependents");
        for query in self.views.values().chain(self.materializations.values()) {
            let view = view_query::StoredQuery::decode(query.as_bytes())?;
            if view.columns().iter().any(|col| depends(col.ty)) {
                return Err(blocked());
            }
        }
        if self
            .tables
            .values()
            .any(|t| t.columns.iter().any(|c| depends(c.ty)))
            || self
                .routines
                .definitions
                .values()
                .filter_map(|f| f.sql.as_ref())
                .any(|sig| {
                    depends(sig.result)
                        || sig.types().into_iter().any(depends)
                        || sig.outputs.iter().any(|c| depends(c.ty))
                })
        {
            return Err(blocked());
        }
        Ok(())
    }

    pub(super) fn clear_scope(
        &mut self,
        schema: &str,
        oid: u32,
        cascade: bool,
        path: &str,
        notices: &mut Vec<SqlError>,
    ) -> Result<()> {
        let names = self
            .relation_oids
            .iter()
            .filter_map(|(key, &id)| {
                let (sid, raw) = unpack(key)?;
                (sid == oid).then_some((id, (key.clone(), raw.to_owned())))
            })
            .collect::<BTreeMap<_, _>>();
        let functions = self
            .routines
            .definitions
            .iter()
            .filter(|(_, d)| d.namespace == oid)
            .collect::<Vec<_>>();
        let types = self
            .enum_types()
            .definitions
            .iter()
            .filter(|(_, d)| d.composite_schema.as_deref() == Some(schema))
            .collect::<Vec<_>>();
        if names.is_empty() && functions.is_empty() && types.is_empty() {
            return Ok(());
        }
        if !cascade {
            return Err(SqlError::new(
                "2BP01",
                format!("cannot drop schema {schema} because other objects depend on it"),
            )
            .hint("Use DROP ... CASCADE to drop the dependent objects too."));
        }
        let mut staged = self.clone();
        let mut tables = Vec::new();
        let mut sequences = Vec::new();
        let mut views = Vec::new();
        // Remove dependents first, but report explicit objects in allocation
        // order. Internal indexes, array types and partitions follow the owner.
        let mut dropped = BTreeMap::new();
        let in_scope = |name: &str| unpack(name).is_some_and(|(sid, _)| sid == oid);
        if self
            .partitions
            .children
            .iter()
            .any(|(child, (parent, ..))| in_scope(parent) != in_scope(child))
        {
            return Err(SqlError::new(
                "2BP01",
                "cannot cascade through a partition in another schema",
            ));
        }
        for &(id, function) in &functions {
            let types = function
                .types()
                .iter()
                .map(|t| t.display_name())
                .collect::<Vec<_>>()
                .join(",");
            dropped.insert(
                *id,
                format!(
                    "drop cascades to function {}.{}({types})",
                    crate::sql::regclass::quote(schema),
                    crate::sql::regclass::quote(&function.name)
                ),
            );
        }
        for (&id, (key, raw)) in &names {
            let name = RelationName::new(None, key.clone());
            let kind = if self.views.contains_key(key) {
                views.push(name);
                "view"
            } else if self.sequences.contains_key(key) {
                sequences.push(name);
                "sequence"
            } else if self.tables.contains_key(key) {
                if self.materialized(key) {
                    staged.materialize(name, Materialize::Drop, EvaluationContext::default())?;
                    "materialized view"
                } else {
                    tables.push(name);
                    "table"
                }
            } else {
                continue;
            };
            if self.partitions.children.contains_key(key)
                || self
                    .sequence_ids
                    .get(key)
                    .and_then(|id| self.sequence_owners.get(id))
                    .is_some_and(|owner| in_scope(&owner.table))
            {
                continue;
            }
            let mut unqualified = RelationName::new(None, raw.clone());
            let search = path.split(',').map(str::trim).collect::<Vec<_>>();
            let visible = Scope {
                catalog: self,
                path: &search,
            }
            .relation(&mut unqualified, false)
            .is_ok()
                && unqualified.name == *key;
            let prefix = if visible {
                String::new()
            } else {
                format!("{}.", crate::sql::regclass::quote(schema))
            };
            dropped.insert(
                id,
                format!(
                    "drop cascades to {kind} {prefix}{}",
                    crate::sql::regclass::quote(raw)
                ),
            );
        }
        for name in views.into_iter().rev() {
            staged.drop_view(name, crate::sql::SearchPath::Public, false, &mut Vec::new())?
        }
        if !tables.is_empty() {
            drop_tables::execute(&mut staged, &tables, crate::sql::SearchPath::Public)?;
        }
        // Removing dependent tables first may also remove an owned sequence.
        for name in sequences {
            if staged.sequences.contains_key(&name.name) {
                staged.drop_sequence(&name)?;
            }
        }
        // The local domain constraints go away with their types. Release
        // these edges before removing routines from the staged catalog.
        if let Some(registry) = &mut staged.enums {
            for (id, _) in &types {
                if let Some(d) = registry.definitions.get_mut(id) {
                    d.uuid_check = None;
                }
            }
        }
        for (_, function) in functions.into_iter().rev() {
            staged.drop_routine(
                RelationName::new(Some(schema.into()), function.name.clone()),
                Some(&function.types()),
                crate::sql::SearchPath::Public,
                crate::sql::parser::RoutineKind::Routine,
            )?;
        }
        // Type drops use RESTRICT after the local relations and routines are
        // gone. A surviving dependency must abort the staged schema change.
        if !types.is_empty() {
            let ids = types
                .iter()
                .flat_map(|&(id, d)| std::iter::once(*id).chain(d.array_oid))
                .collect();
            staged.guard_type_dependents(&ids)?;
        }
        for (&id, def) in types.into_iter().rev() {
            let name = RelationName::new(Some(schema.into()), def.name.clone());
            if self.enum_types().domain(id).is_some() {
                staged.drop_domain(name, crate::sql::SearchPath::Public, false, &mut Vec::new())?;
            } else if self.enum_types().base.composites.contains_key(&id) {
                staged.drop_composite(
                    name,
                    false,
                    &mut Vec::new(),
                    EvaluationContext::default(),
                )?;
            } else {
                return Err(SqlError::new("0A000", "unsupported schema type dependency"));
            }
            dropped.insert(
                id,
                format!(
                    "drop cascades to type {}.{}",
                    crate::sql::regclass::quote(schema),
                    crate::sql::regclass::quote(&def.name)
                ),
            );
        }
        staged.class_catalog.take();
        staged.enum_type_catalog.take();
        staged.column_catalogs = Default::default();
        staged.routine_catalog.take();
        staged.routines.invalidate();
        staged
            .validate()
            .map_err(|_| SqlError::new("2BP01", "schema contains unsupported dependents"))?;
        if names
            .values()
            .any(|(key, _)| staged.relation_oids.contains_key(key))
        {
            return Err(SqlError::new(
                "2BP01",
                "schema contains unsupported dependents",
            ));
        }
        let mut dropped = dropped.into_values().collect::<Vec<_>>();
        if dropped.len() == 1 {
            notices.push(SqlError::new("00000", dropped.remove(0)))
        } else if !dropped.is_empty() {
            notices.push(
                SqlError::new(
                    "00000",
                    format!("drop cascades to {} other objects", dropped.len()),
                )
                .detail(dropped.join("\n")),
            )
        }
        *self = staged;
        Ok(())
    }
}
