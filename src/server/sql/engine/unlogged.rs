use super::*;

impl Catalog {
    pub(super) fn unlogged_names(&self) -> BTreeSet<&str> {
        let mut names = BTreeSet::new();
        for (name, t) in &self.tables {
            if t.unlogged {
                names.insert(name.as_str());
                names.extend(t.index_names());
            }
        }
        for (id, owner) in &self.sequence_owners {
            if self.tables.get(&owner.table).is_some_and(|t| t.unlogged) {
                if let Some((name, _, _)) = self.sequence(*id) {
                    names.insert(name);
                }
            }
        }
        names
    }
    pub(super) fn validate_persistence(&self) -> Result<()> {
        let transient: BTreeSet<_> = self
            .tables
            .iter()
            .filter(|(_, t)| t.unlogged)
            .filter_map(|(n, _)| self.relation_oids.get(n))
            .collect();
        if !transient.is_empty()
            && self.tables.values().any(|t| {
                !t.unlogged
                    && t.foreign_keys
                        .iter()
                        .any(|fk| transient.contains(&fk.parent))
            })
        {
            return Err(SqlError::new(
                "42P16",
                "constraints on permanent tables may reference only permanent tables",
            ));
        }
        Ok(())
    }

    // Both the delta base and the new state must describe the same durable
    // heaps, even after an explicit checkpoint or a sequence-only commit.
    pub(crate) fn durable_catalog(&self) -> Result<Cow<'_, Self>> {
        if !self.tables.values().any(|t| t.unlogged) {
            return Ok(Cow::Borrowed(self));
        }
        self.validate()?;
        let mut image = self.clone();
        for t in image.tables.values_mut().filter(|t| t.unlogged) {
            t.rows = Default::default();
            t.heap = None;
            t.estimated_rows = None;
            t.rebuild_indexes()?;
        }
        for (id, owner) in &self.sequence_owners {
            if self.tables[&owner.table].unlogged {
                let (_, def, _) = self
                    .sequence(*id)
                    .ok_or_else(|| limit("missing owned sequence"))?;
                image.sequence_values.insert(*id, def.initial_state());
            }
        }
        Ok(Cow::Owned(image))
    }
}
