use super::*;
use crate::sql::parser::OnCommit;

#[derive(Clone, Default)]
pub(super) struct Temporary {
    pub(super) ids: command_ids::Commands,
    pub(super) namespace: u32,
    pub(super) names: BTreeMap<String, u32>,
    pub(super) owners: BTreeMap<u32, u32>,
    pub(super) had_children: BTreeSet<u32>,
    actions: BTreeMap<u32, OnCommit>,
}

impl Catalog {
    // Make range and completed base types visible to temporary table operations for the
    // duration of one statement. Never retain the public definitions in
    // session state after rollback or DROP TYPE.
    pub(in crate::sql) fn with_public_ranges<T>(
        &mut self,
        public: &Catalog,
        read: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let mut added = Vec::new();
        let local = self.enums.as_mut().expect("initialized type registry");
        for (&oid, definition) in &public.enum_types().definitions {
            let base = public
                .enum_types()
                .base
                .types
                .get(&oid)
                .and_then(Option::as_ref);
            if (definition.range.is_some() || base.is_some())
                && !local.definitions.contains_key(&oid)
                && local.resolve(None, &definition.name).is_none()
            {
                if let Some(base) = base {
                    for (routine, _) in base.codecs() {
                        let function = public
                            .routines
                            .definitions
                            .get(&routine)
                            .ok_or_else(|| limit("missing base codec"))?;
                        self.routines.definitions.insert(routine, function.clone());
                    }
                    local.base.types.insert(oid, Some(base.clone()));
                }
                local.definitions.insert(oid, definition.clone());
                added.push(oid);
            }
        }
        let result = read(self);
        if !added.is_empty() {
            let local = self.enums.as_mut().expect("initialized type registry");
            for oid in added {
                local.definitions.remove(&oid);
                if let Some(Some(base)) = local.base.types.remove(&oid) {
                    for (routine, _) in base.codecs() {
                        self.routines.definitions.remove(&routine);
                    }
                }
            }
            self.range_catalog.take();
            self.enum_type_catalog.take();
        }
        result
    }

    pub(in crate::sql) fn guard_view_inputs(
        &self,
        public: &Self,
        targets: &[RelationName],
    ) -> Result<()> {
        for name in targets {
            if let Some(id) = public.relation_oids.get(&name.name) {
                for definition in self.views.values() {
                    if view_query::StoredQuery::decode(definition.as_bytes())?.depends_on(*id) {
                        return Err(SqlError::new(
                            "2BP01",
                            format!("cannot drop table {name} because other objects depend on it"),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    // View dependencies outside this session catalog are read from the
    // current public snapshot. Existing views pin OIDs across commands.
    pub(in crate::sql) fn borrow_view_inputs(
        &mut self,
        public: &Self,
        statement: &Statement,
        actor: Option<u32>,
    ) -> Result<Vec<String>> {
        let mut sources = BTreeSet::new();
        if let Statement::CreateView(_, query, ..) = statement {
            let mut names = BTreeSet::new();
            collect_query_sources(query, &mut names)?;
            for n in names {
                if n.schema.as_deref().is_some_and(|s| s != "public") {
                    return Err(limit("unsupported view source namespace"));
                }
                if !self.has_temp_relation(&n.name) && public.tables.contains_key(&n.name) {
                    sources.insert(n.name.clone());
                }
            }
        }
        for (view, definition) in &self.views {
            // DROP can release a stale external dependency, even if another
            // session already removed the input.
            if matches!(statement,Statement::DropView(name,..) if name.name==*view) {
                continue;
            }
            let query = view_query::StoredQuery::decode(definition.as_bytes())?;
            for oid in query.dependency_oids() {
                if self.relation_oids.values().any(|id| *id == oid) {
                    continue;
                }
                let name = public
                    .relation_oids
                    .iter()
                    .find(|(_, id)| **id == oid)
                    .map(|(name, _)| name)
                    .ok_or_else(|| {
                        SqlError::new("42P01", "temporary view input no longer exists")
                    })?;
                if self.has_temp_relation(name) {
                    return Err(limit("conflicting temporary view input"));
                }
                sources.insert(name.clone());
            }
        }
        if !sources.is_empty() && actor.is_some_and(|id| id != 10) {
            return Err(SqlError::new(
                "0A000",
                "temporary view access to shared relations is restricted",
            ));
        }
        for name in &sources {
            self.include_join_table(
                public,
                &RelationName::new(Some("public".into()), name.clone()),
            )?;
        }
        Ok(sources.into_iter().collect())
    }
    pub(in crate::sql) fn release_view_inputs(&mut self, names: Vec<String>) {
        for name in names {
            if let Some(table) = self.tables.remove(&name) {
                for index in table.index_names() {
                    self.relation_oids.remove(index);
                }
            }
            self.relation_oids.remove(&name);
            self.column_catalogs = Default::default();
            self.class_catalog.take();
        }
    }
    pub(in crate::sql) fn include_join_table(
        &mut self,
        public: &Catalog,
        name: &RelationName,
    ) -> Result<()> {
        let source = table(public, name)?;
        if source
            .index_names()
            .any(|index| self.relation_oids.contains_key(index))
        {
            return Err(limit("conflicting temporary index name"));
        }
        for index in source.index_names() {
            self.relation_oids
                .insert(index.to_owned(), public.relation_oids[index]);
        }
        self.tables.insert(name.name.clone(), source.clone());
        self.relation_oids
            .insert(name.name.clone(), public.relation_oids[&name.name]);
        self.column_catalogs = Default::default();
        Ok(())
    }
    pub(in crate::sql) fn start_temporary(&mut self, public: &Catalog) -> Result<()> {
        self.merge_relation_allocator(public);
        self.routines.temporary_operators = true;
        if self.temporary.is_none() {
            self.temporary = Some(Box::new(Temporary {
                namespace: self.reserve_relation_oid()?,
                ..Default::default()
            }));
        }
        Ok(())
    }

    pub(super) fn relation_owner(&self, oid: u32) -> u32 {
        if let Some(entry) = self
            .namespaces
            .scoped
            .values()
            .find(|entry| entry.oid == oid)
        {
            return entry.owner;
        }
        self.temporary
            .as_ref()
            .and_then(|temp| temp.owners.get(&oid))
            .copied()
            .unwrap_or_else(|| self.namespaces.acls.owner_id(oid))
    }

    pub(in crate::sql) fn temp_namespace(&self) -> Option<u32> {
        self.temporary.as_ref().map(|t| t.namespace)
    }
    pub(in crate::sql) fn has_temp_relation(&self, name: &str) -> bool {
        self.relation_oids.contains_key(name)
    }
    pub(in crate::sql) fn owns_temporary(&self, role: u32, name: &str) -> bool {
        self.relation_oids
            .get(name)
            .is_some_and(|id| self.relation_owner(*id) == role)
    }
    pub(in crate::sql) fn temp_owned_by(&self, owner: u32) -> bool {
        self.temporary
            .as_ref()
            .is_some_and(|t| t.owners.values().any(|id| *id == owner))
    }

    pub(in crate::sql) fn update_temporary(
        &mut self,
        owner: u32,
        on_commit: Option<(String, OnCommit)>,
    ) {
        let state = self.temporary.as_mut().expect("session catalog");
        let live = self
            .relation_oids
            .values()
            .copied()
            .collect::<BTreeSet<_>>();
        if let Some((name, action)) = on_commit {
            let oid = self.relation_oids[&name];
            // CREATE IF NOT EXISTS cannot change the existing table's action.
            if state.names.get(&name) != Some(&oid) {
                state.actions.insert(oid, action);
            }
        }
        state.names.clone_from(&self.relation_oids);
        state.owners.retain(|oid, _| live.contains(oid));
        state.actions.retain(|oid, _| live.contains(oid));
        state.had_children.retain(|oid| live.contains(oid));
        for &oid in &live {
            state.owners.entry(oid).or_insert(owner);
        }
        for t in self.tables.values() {
            for p in &t.parents {
                state.had_children.insert(self.relation_oids[p]);
            }
        }
        self.class_catalog.take();
    }

    pub(super) fn refresh_subclasses(&mut self, target: Option<&RelationName>, role: Option<u32>) {
        if let Some(state) = &mut self.temporary {
            state.had_children.retain(|oid| {
                role.is_some_and(|id| state.owners.get(oid) != Some(&id))
                    || target.is_some_and(|t| self.relation_oids.get(&t.name) != Some(oid))
            });
        }
    }

    pub(in crate::sql) fn finish_temporary(&mut self) -> Result<()> {
        self.end_commands();
        let mut drop = Vec::new();
        if let Some(state) = &self.temporary {
            // DELETE ROWS truncates the set together, even if a referencing
            // table is empty. Check before clearing any rows.
            for (child, table) in &self.tables {
                if state.actions.get(&self.relation_oids[child]) == Some(&OnCommit::DeleteRows) {
                    continue;
                }
                for key in &table.foreign_keys {
                    if state.actions.get(&key.parent) == Some(&OnCommit::DeleteRows) {
                        let (parent, _) = key.parent(self)?;
                        return Err(SqlError::new("0A000", "unsupported ON COMMIT and foreign key combination")
                            .detail(format!(r#"Table "{child}" references "{parent}", but they do not have the same ON COMMIT setting."#)));
                    }
                }
            }
            for (name, t) in &mut self.tables {
                let action = state.actions.get(&self.relation_oids[name]);
                if action == Some(&OnCommit::Drop) {
                    drop.push(RelationName::new(None, name.clone()));
                } else if action == Some(&OnCommit::DeleteRows) {
                    t.rows = Default::default();
                    t.heap = None;
                    t.rebuild_indexes()?;
                }
            }
        }
        if !drop.is_empty() {
            drop_tables::expand_inheritance(self, &mut drop, &mut Vec::new());
            drop_tables::execute(self, &drop, crate::sql::SearchPath::Public)?;
            let state = self.temporary.as_mut().expect("session catalog");
            state.names.clone_from(&self.relation_oids);
            let live = self
                .relation_oids
                .values()
                .copied()
                .collect::<BTreeSet<_>>();
            state.owners.retain(|oid, _| live.contains(oid));
            state.actions.retain(|oid, _| live.contains(oid));
            state.had_children.retain(|oid| live.contains(oid));
            self.class_catalog.take();
        }
        Ok(())
    }

    // Keep session-local metadata separate from the committed catalog.
    pub(in crate::sql) fn with_temporary_classes(&self, local: &Catalog) -> Self {
        let mut view = self.clone();
        if local.tables.values().any(|t| {
            !t.attribute_stats.is_empty()
                || t.null_counts.is_some()
                || t.ordered_indexes
                    .iter()
                    .any(|i| !i.attribute_stats.is_empty())
        }) {
            view.column_catalogs.include_temp_stats(self, local);
        }
        let mut class = system_catalogs::classes(self);
        let extras = system_catalogs::classes(local);
        let mut rows = class.rows.to_vec();
        rows.extend(extras.rows.iter().filter(|row|matches!(row.first(),Some(Value::Integer(oid)) if *oid>=relation_identity::FIRST_USER_OID as i64)).cloned());
        class.rows = rows.into();
        view.class_catalog = std::sync::OnceLock::from(Box::new(class));
        view.temporary = local.temporary.clone();
        if let Some(types) = view.enums.as_mut()
            && !types.base.types.is_empty()
        {
            local.result_columns(types);
        }
        if let Some(id) = local.temp_namespace() {
            let mut namespaces = self.namespaces.table();
            let mut rows = namespaces.rows.to_vec();
            rows.push(vec![
                Value::Integer(id.into()),
                Value::Text(format!("pg_temp_{id}")),
                Value::Integer(10),
            ]);
            namespaces.rows = rows.into();
            view.namespace_catalog = std::sync::OnceLock::from(Box::new(namespaces));
        }
        view.column_catalogs.temporary_indexes = Some(local.index_definitions());
        let mut sizes = self.sizes();
        std::sync::Arc::make_mut(&mut sizes).extend(local.sizes().iter().map(|(&id, &n)| (id, n)));
        view.column_catalogs.snapshot_sizes = Some(sizes);
        view
    }
}

pub(in crate::sql) fn resolves_schema(query: &mut Select) -> Result<bool> {
    let mut pending = false;
    for item in &mut query.items {
        if let crate::sql::parser::Item::Expr(expr, _) = item {
            view_query::expressions(expr, &mut |e| {
                if matches!(&e.kind, crate::sql::parser::ExprKind::Call(name, _) if name == "current_schema")
                {
                    pending = true;
                }
                Ok(())
            })?;
        }
    }
    Ok(pending)
}
