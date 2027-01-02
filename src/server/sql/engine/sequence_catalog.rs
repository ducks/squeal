use super::super::sequence::{Definition, State};
use super::*;

impl Catalog {
    pub(in super::super) fn validate_sequence_state(&self) -> Result<()> {
        if self.sequence_format.is_none() {
            if self.next_sequence_id.is_some()
                || !self.sequence_ids.is_empty()
                || !self.sequence_values.is_empty()
            {
                return Err(limit("invalid stored sequence format"));
            }
            return Ok(());
        }
        if self.sequence_format != Some(1) {
            return Err(limit("invalid stored sequence format"));
        }
        let invalid = || limit("invalid stored sequence state");
        let next = self
            .next_sequence_id
            .filter(|id| *id > 0)
            .ok_or_else(invalid)?;
        if self.sequence_ids.len() != self.sequences.len()
            || self.sequence_values.len() != self.sequences.len()
        {
            return Err(invalid());
        }
        let mut ids = BTreeSet::new();
        for (name, definition) in &self.sequences {
            let id = *self.sequence_ids.get(name).ok_or_else(invalid)?;
            if id == 0 || id >= next || !ids.insert(id) {
                return Err(invalid());
            }
            if !self
                .sequence_values
                .get(&id)
                .is_some_and(|state| definition.valid_state(state))
            {
                return Err(invalid());
            }
        }
        Ok(())
    }

    pub(in super::super) fn migrate_sequences(&mut self) -> Result<bool> {
        self.validate()?;
        let ownership_migrated = self.ownership_format.is_none();
        self.ownership_format = Some(1);
        if self.sequence_format.is_some() {
            return Ok(ownership_migrated);
        }
        self.sequence_format = Some(1);
        self.next_sequence_id = Some(1);
        for (name, definition) in &self.sequences {
            let id = self.next_sequence_id.unwrap();
            self.next_sequence_id = Some(id + 1);
            self.sequence_ids.insert(name.clone(), id);
            self.sequence_values.insert(id, definition.initial_state());
        }
        self.validate()?;
        Ok(true)
    }

    pub(in super::super) fn reserve_sequence_id(&mut self) -> Result<u64> {
        let id = self
            .next_sequence_id
            .ok_or_else(|| limit("sequence catalog requires migration"))?;
        let next = id
            .checked_add(1)
            .ok_or_else(|| limit("sequence identity space exhausted"))?;
        self.next_sequence_id = Some(next);
        Ok(id)
    }

    pub(super) fn insert_sequence(&mut self, name: String, definition: Definition) -> Result<()> {
        self.check_relation_oid_capacity()?;
        let oid = self.reserve_relation_oid()?;
        // Temporary OIDs are reserved from the shared allocator, even on
        // rollback. Use them in the session-private identity space to avoid
        // accidentally inheriting currval after dropping the last object.
        let id = if self.temporary.is_some() {
            let id = (1_u64 << 63) | u64::from(oid);
            self.next_sequence_id = Some(self.next_sequence_id.unwrap_or(1).max(id + 1));
            id
        } else {
            self.reserve_sequence_id()?
        };
        self.relation_oids.insert(name.clone(), oid);
        self.sequence_values.insert(id, definition.initial_state());
        self.sequence_ids.insert(name.clone(), id);
        self.sequences.insert(name, definition);
        self.column_catalogs = Default::default();
        Ok(())
    }

    pub(super) fn sequence_label(&self, key: &str) -> Result<String> {
        use crate::sql::regclass::quote;
        let Some((namespace, raw)) = scoped::unpack(key) else {
            return Ok(quote(key));
        };
        let schema = self
            .namespaces
            .grants()
            .into_keys()
            .find(|s| self.namespaces.oid(s) == Some(namespace))
            .ok_or_else(|| limit("missing sequence schema"))?;
        Ok(format!("{}.{}", quote(&schema), quote(raw)))
    }

    pub(super) fn drop_sequence(&mut self, name: &RelationName) -> Result<()> {
        self.require_no_view_dependents(&name.name)?;
        if self.views.contains_key(&name.name) {
            return Err(
                SqlError::new("42809", format!("\"{}\" is not a sequence", name.name))
                    .hint("Use DROP VIEW to remove a view."),
            );
        }
        if let Ok(id) = self.sequence_id(name) {
            if self.tables.values().any(|table| {
                table
                    .defaults
                    .values()
                    .any(|default| default.sequence_id() == Some(id))
            }) {
                return Err(SqlError::new(
                    "2BP01",
                    format!(
                        "cannot drop sequence {} because other objects depend on it",
                        self.sequence_label(&name.name)?
                    ),
                ));
            }
        }
        if self.tables.contains_key(&name.name) {
            return Err(
                SqlError::new("42809", format!("\"{}\" is not a sequence", name.name))
                    .hint("Use DROP TABLE to remove a table."),
            );
        }
        if !self.remove_sequence(&name.name) {
            return Err(SqlError::new(
                "42P01",
                format!("sequence \"{name}\" does not exist"),
            ));
        }
        self.class_catalog.take();
        Ok(())
    }

    pub(super) fn remove_sequence(&mut self, name: &str) -> bool {
        self.column_catalogs = Default::default();
        if self.sequences.remove(name).is_none() {
            return false;
        }
        if let Some(oid) = self.relation_oids.remove(name) {
            self.namespaces.acls.remove(oid);
        }
        if let Some(id) = self.sequence_ids.remove(name) {
            self.sequence_values.remove(&id);
            self.sequence_owners.remove(&id);
            self.restarted_sequences.remove(&id);
        }
        true
    }

    pub(in super::super) fn remap_sequence_id(&mut self, name: &str, id: u64) -> Result<()> {
        let old = *self
            .sequence_ids
            .get(name)
            .ok_or_else(|| limit("new sequence identity missing"))?;
        let state = self
            .sequence_values
            .remove(&old)
            .ok_or_else(|| limit("new sequence state missing"))?;
        self.sequence_ids.insert(name.into(), id);
        self.sequence_values.insert(id, state);
        if let Some(owner) = self.sequence_owners.remove(&old) {
            self.sequence_owners.insert(id, owner);
        }
        self.next_sequence_id = Some(
            self.next_sequence_id.unwrap_or(1).max(
                id.checked_add(1)
                    .ok_or_else(|| limit("sequence identity space exhausted"))?,
            ),
        );
        Ok(())
    }

    pub(in super::super) fn sequence_id(&self, name: &RelationName) -> Result<u64> {
        self.sequence_id_with_path(name, super::super::SearchPath::Public)
    }

    pub(in super::super) fn sequence_id_with_path(
        &self,
        name: &RelationName,
        path: super::super::SearchPath,
    ) -> Result<u64> {
        let scoped;
        let key = if let Some(schema) = name
            .schema
            .as_deref()
            .filter(|s| *s != "public" && self.namespaces.oid(s).is_some())
        {
            scoped = self.schema_relation(schema, &name.name)?;
            Some(scoped.as_str())
        } else {
            path.public_visible(name.schema.as_deref())
                .then_some(name.name.as_str())
        };
        if let Some(key) = key {
            if let Some(id) = self.sequence_ids.get(key) {
                return Ok(*id);
            }
            if self.tables.contains_key(key) {
                return Err(SqlError::new(
                    "42809",
                    format!("\"{}\" is not a sequence", name.name),
                ));
            }
        }
        Err(SqlError::new(
            "42P01",
            format!("relation \"{name}\" does not exist"),
        ))
    }

    pub(in super::super) fn sequence(&self, id: u64) -> Option<(&str, &Definition, State)> {
        let (name, _) = self.sequence_ids.iter().find(|(_, value)| **value == id)?;
        Some((
            name,
            self.sequences.get(name)?,
            *self.sequence_values.get(&id)?,
        ))
    }

    pub(in super::super) fn set_sequence_state(&mut self, id: u64, state: State) -> Result<()> {
        let (_, definition, _) = self
            .sequence(id)
            .ok_or_else(|| limit("sequence identity missing"))?;
        if !definition.valid_state(&state) {
            return Err(limit("invalid sequence state update"));
        }
        self.sequence_values.insert(id, state);
        Ok(())
    }

    pub(in super::super) fn merge_sequence_state(&mut self, committed: &Catalog) {
        self.next_sequence_id = Some(
            self.next_sequence_id
                .unwrap_or(1)
                .max(committed.next_sequence_id.unwrap_or(1)),
        );
        for (id, state) in &mut self.sequence_values {
            if self.restarted_sequences.contains_key(id) {
                continue;
            }
            if let Some(latest) = committed.sequence_values.get(id) {
                *state = *latest;
            }
        }
    }
}
