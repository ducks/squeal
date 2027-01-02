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
    // Make range types visible to temporary table operations for the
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
            if definition.range.is_some()
                && !local.definitions.contains_key(&oid)
                && local.resolve(None, &definition.name).is_none()
            {
                local.definitions.insert(oid, definition.clone());
                added.push(oid);
            }
        }
        let result = read(self);
        if !added.is_empty() {
            let local = self.enums.as_mut().expect("initialized type registry");
            for oid in added {
                local.definitions.remove(&oid);
            }
            self.range_catalog.take();
            self.enum_type_catalog.take();
        }
        result
    }

    pub(in crate::sql) fn include_join_table(
        &mut self,
        public: &Catalog,
        name: &RelationName,
    ) -> Result<()> {
        let source = table(public, name)?;
        self.tables.insert(name.name.clone(), source.clone());
        self.relation_oids
            .insert(name.name.clone(), public.relation_oids[&name.name]);
        self.column_catalogs = Default::default();
        Ok(())
    }
    pub(in crate::sql) fn start_temporary(&mut self, public: &Catalog) -> Result<()> {
        self.merge_relation_allocator(public);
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
        view.column_catalogs.temporary_indexes = Some(local.index_definitions());
        let mut sizes = self.sizes();
        std::sync::Arc::make_mut(&mut sizes).extend(local.sizes().iter().map(|(&id, &n)| (id, n)));
        view.column_catalogs.snapshot_sizes = Some(sizes);
        view
    }
}
