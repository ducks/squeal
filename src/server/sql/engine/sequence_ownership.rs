use super::*;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Owner {
    pub table: String,
    pub column: usize,
}

impl Owner {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.table.len() + 128
    }
}

impl Catalog {
    pub(super) fn ownership_bytes(&self) -> usize {
        self.sequence_owners.values().map(Owner::bytes).sum()
    }

    pub(super) fn validate_sequence_ownership(&self) -> Result<()> {
        let invalid = || limit("invalid stored sequence ownership");
        match self.ownership_format {
            None if self.sequence_owners.is_empty() => return Ok(()),
            Some(1) => {}
            _ => return Err(invalid()),
        }
        for (id, owner) in &self.sequence_owners {
            if self.sequence(*id).is_none()
                || self
                    .tables
                    .get(&owner.table)
                    .is_none_or(|table| owner.column >= table.columns.len())
            {
                return Err(invalid());
            }
        }
        Ok(())
    }

    pub(super) fn alter_sequence_owner(
        &mut self,
        name: RelationName,
        owner: Option<(RelationName, String)>,
        path: super::super::SearchPath,
    ) -> Result<Output> {
        require_writable_with_path(&name, path, "relation")?;
        if self.tables.contains_key(&name.name) {
            return Err(SqlError::new(
                "42809",
                format!("cannot open relation \"{}\"", name.name),
            ));
        }
        let id = self.sequence_id(&name)?;
        if self.sequence_owners.get(&id).is_some_and(|owner| {
            self.tables
                .get(&owner.table)
                .and_then(|t| t.generation(owner.column))
                .is_some_and(Generation::identity)
        }) {
            return Err(SqlError::new(
                "0A000",
                "cannot change ownership of identity sequence",
            ));
        }
        let replacement = owner
            .map(|(name, column)| {
                if path.public_visible(name.schema.as_deref())
                    && self.sequences.contains_key(&name.name)
                {
                    return Err(SqlError::new(
                        "42809",
                        format!("sequence cannot be owned by relation \"{}\"", name.name),
                    ));
                }
                let target = table_with_path(self, &name, path)?;
                require_writable_with_path(&name, path, "relation")?;
                let column = target
                    .columns
                    .iter()
                    .position(|c| c.name == column)
                    .ok_or_else(|| {
                        if matches!(
                            column.as_str(),
                            "ctid" | "xmin" | "xmax" | "cmin" | "cmax" | "tableoid"
                        ) {
                            return SqlError::new(
                                "0A000",
                                "sequence ownership by system columns is not supported",
                            );
                        }
                        SqlError::new(
                            "42703",
                            format!(
                                "column \"{column}\" of relation \"{}\" does not exist",
                                name.name
                            ),
                        )
                    })?;
                Ok(Owner {
                    table: name.name,
                    column,
                })
            })
            .transpose()?;
        let current = self.sequence_owners.get(&id).map_or(0, Owner::bytes);
        let payload = self.metadata_bytes()
            + self.ownership_bytes()
            + self.relation_oid_bytes()
            + self
                .sequences
                .iter()
                .map(|(name, definition)| definition.bytes(name))
                .sum::<usize>()
            + self
                .tables
                .values()
                .map(|table| {
                    table
                        .defaults
                        .values()
                        .map(defaults::StoredDefault::bytes)
                        .sum::<usize>()
                        + table.rows.iter().flatten().map(Value::bytes).sum::<usize>()
                })
                .sum::<usize>();
        payload
            .checked_sub(current)
            .and_then(|n| n.checked_add(replacement.as_ref().map_or(0, Owner::bytes)))
            .filter(|n| *n <= MAX_CATALOG_BYTES)
            .ok_or_else(|| limit("volatile catalog memory limit exceeded"))?;
        // Columns and relation names are immutable in the supported DDL subset.
        // DROP removes ownership before a name can be reused by another table.
        if let Some(owner) = replacement {
            self.sequence_owners.insert(id, owner);
        } else {
            self.sequence_owners.remove(&id);
        }
        self.ownership_format = Some(1);
        Ok(Output::command("ALTER SEQUENCE"))
    }

    pub(super) fn remove_owned_sequences(&mut self, targets: &BTreeSet<&str>) -> Result<()> {
        let owned: BTreeSet<_> = self
            .sequence_owners
            .iter()
            .filter(|(_, owner)| targets.contains(owner.table.as_str()))
            .map(|(id, _)| *id)
            .collect();
        for (name, target) in &self.tables {
            if targets.contains(name.as_str()) {
                continue;
            }
            if let Some(id) = target
                .defaults
                .values()
                .filter_map(defaults::StoredDefault::sequence_id)
                .find(|id| owned.contains(id))
            {
                let table = &self.sequence_owners[&id].table;
                return Err(SqlError::new(
                    "2BP01",
                    format!("cannot drop table {table} because other objects depend on it"),
                ));
            }
        }
        let names: Vec<_> = self
            .sequence_ids
            .iter()
            .filter(|(_, id)| owned.contains(id))
            .map(|(name, _)| name.clone())
            .collect();
        for name in &names {
            self.require_no_view_dependents(name)?;
        }
        for name in names {
            self.remove_sequence(&name);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{parser, run};

    #[test]
    fn ownership_utility_is_nonexecuting_and_unsupported_forms_are_atomic() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE owner (id int)", &mut catalog).unwrap();
        run("CREATE SEQUENCE ids", &mut catalog).unwrap();
        let original = serde_json::to_value(&catalog).unwrap();
        for sql in [
            "ALTER SEQUENCE ids RESTART WITH 10",
            "ALTER SEQUENCE ids OWNED BY owner.id OWNED BY NONE",
            "ALTER SEQUENCE ids OWNED BY missing.id",
            "ALTER SEQUENCE ids OWNED BY owner.missing",
            "ALTER SEQUENCE ids OWNED BY owner.ctid",
            "ALTER SEQUENCE ids OWNED BY database.public.owner.id",
        ] {
            assert!(run(sql, &mut catalog).is_err(), "{sql}");
            assert_eq!(serde_json::to_value(&catalog).unwrap(), original, "{sql}");
        }
        let plan =
            write::prepare_utility(parser::parse("ALTER SEQUENCE ids OWNED BY owner.id").unwrap())
                .unwrap();
        assert!(plan.describe().is_empty());
        assert_eq!(serde_json::to_value(&catalog).unwrap(), original);
        super::super::execute(plan.into_statement(), &mut catalog).unwrap();
        run("DROP TABLE owner", &mut catalog).unwrap();
        assert!(catalog.sequences.is_empty());
    }

    #[test]
    fn ownership_drop_is_atomic_and_distinct_from_defaults() {
        let mut catalog = Catalog::default();
        for sql in [
            "CREATE SEQUENCE ids",
            "CREATE TABLE owner (id int DEFAULT nextval('ids'))",
            "CREATE TABLE other (id int DEFAULT nextval('ids'))",
            "ALTER SEQUENCE ids OWNED BY public.owner.id",
        ] {
            run(sql, &mut catalog).unwrap();
        }
        let original = serde_json::to_value(&catalog).unwrap();
        assert_eq!(
            run("DROP TABLE owner", &mut catalog).err().unwrap().code,
            "2BP01"
        );
        assert_eq!(serde_json::to_value(&catalog).unwrap(), original);
        run("DROP TABLE other", &mut catalog).unwrap();
        run("DROP TABLE owner", &mut catalog).unwrap();
        assert!(catalog.sequences.is_empty());
        assert!(catalog.sequence_owners.is_empty());
        catalog.validate().unwrap();
    }

    #[test]
    fn none_retarget_and_name_reuse_do_not_retain_stale_edges() {
        let mut catalog = Catalog::default();
        for sql in [
            "CREATE TABLE owner (id int)",
            "CREATE TABLE replacement (id text)",
            "CREATE SEQUENCE ids",
            "ALTER SEQUENCE ids OWNED BY owner.id",
            "ALTER SEQUENCE ids OWNED BY replacement.id",
            "DROP TABLE owner",
            "CREATE TABLE owner (id int)",
            "DROP TABLE owner",
        ] {
            run(sql, &mut catalog).unwrap();
        }
        assert!(catalog.sequences.contains_key("ids"));
        run("ALTER SEQUENCE ids OWNED BY NONE", &mut catalog).unwrap();
        run("DROP TABLE replacement", &mut catalog).unwrap();
        assert!(catalog.sequences.contains_key("ids"));
        run("CREATE TABLE owner (id int)", &mut catalog).unwrap();
        run("ALTER SEQUENCE ids OWNED BY owner.id", &mut catalog).unwrap();
        let previous_id = catalog.sequence_ids["ids"];
        run("DROP SEQUENCE ids", &mut catalog).unwrap();
        run("CREATE SEQUENCE ids", &mut catalog).unwrap();
        assert_ne!(catalog.sequence_ids["ids"], previous_id);
        run("DROP TABLE owner", &mut catalog).unwrap();
        assert!(catalog.sequences.contains_key("ids"));
        catalog.validate().unwrap();
    }

    #[test]
    fn ownership_snapshot_projection_is_bounded_and_valid() {
        let mut catalog = Catalog::default();
        for sql in [
            "CREATE TABLE owner (id int)",
            "CREATE SEQUENCE ids",
            "ALTER SEQUENCE ids OWNED BY owner.id",
            "CREATE TABLE reader (id int DEFAULT nextval('ids'))",
        ] {
            run(sql, &mut catalog).unwrap();
        }
        let Statement::Select(select) = parser::parse("SELECT * FROM reader").unwrap() else {
            panic!()
        };
        let snapshot = catalog.snapshot_for_select(&select, MAX_BYTES).unwrap();
        snapshot.catalog().validate().unwrap();
        assert!(!snapshot.catalog().tables.contains_key("owner"));
        assert!(snapshot.catalog().sequence_owners.is_empty());
        assert!(
            catalog
                .snapshot_for_select(&select, snapshot.payload_bytes() - 1)
                .is_err()
        );
        assert_eq!(
            run("DROP TABLE owner", &mut catalog).err().unwrap().code,
            "2BP01"
        );
        run("ALTER SEQUENCE ids OWNED BY reader.id", &mut catalog).unwrap();
        let snapshot = catalog.snapshot_for_select(&select, MAX_BYTES).unwrap();
        snapshot.catalog().validate().unwrap();
        assert_eq!(snapshot.catalog().sequence_owners.len(), 1);
    }

    #[test]
    fn ownership_storage_validation_and_legacy_migration() {
        let mut catalog = Catalog::default();
        for sql in [
            "CREATE TABLE owner (id int)",
            "CREATE SEQUENCE ids",
            "ALTER SEQUENCE ids OWNED BY owner.id",
        ] {
            run(sql, &mut catalog).unwrap();
        }
        let stored = serde_json::to_value(&catalog).unwrap();
        for field in ["ownership_format", "sequence_owners"] {
            let mut corrupt = stored.clone();
            corrupt.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<Catalog>(corrupt).is_err());
        }
        let id = catalog.sequence_ids["ids"].to_string();
        for owner in [
            serde_json::json!({"table":"missing","column":0}),
            serde_json::json!({"table":"owner","column":1}),
        ] {
            let mut corrupt = stored.clone();
            corrupt["sequence_owners"][&id] = owner;
            assert!(
                serde_json::from_value::<Catalog>(corrupt)
                    .unwrap()
                    .validate()
                    .is_err()
            );
        }
        let mut old = stored;
        old.as_object_mut().unwrap().remove("ownership_format");
        old.as_object_mut().unwrap().remove("sequence_owners");
        let mut old: Catalog = serde_json::from_value(old).unwrap();
        assert!(old.migrate_sequences().unwrap());
        assert!(!old.migrate_sequences().unwrap());
        assert_eq!(old.ownership_format, Some(1));
        old.validate().unwrap();
    }
}
