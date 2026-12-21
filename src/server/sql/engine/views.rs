use super::*;

impl Catalog {
    pub(in super::super) fn has_view(&self, name: &str) -> bool {
        self.views.contains_key(name)
    }

    pub(super) fn create_view(
        &mut self,
        name: RelationName,
        query: Select,
        aliases: Vec<String>,
        replace: bool,
        context: BindingContext,
    ) -> Result<()> {
        if name.schema.is_none() && context.search_path == super::super::SearchPath::Empty {
            return Err(SqlError::new(
                "3F000",
                "no schema has been selected to create in",
            ));
        }
        require_writable_with_path(&name, context.search_path, "view")?;
        let exists = self.views.contains_key(&name.name);
        if self.tables.contains_key(&name.name) || self.sequences.contains_key(&name.name) {
            return Err(if replace {
                SqlError::new("42809", format!("\"{}\" is not a view", name.name))
            } else {
                SqlError::new(
                    "42P07",
                    format!("relation \"{}\" already exists", name.name),
                )
            });
        }
        if exists && !replace {
            return Err(SqlError::new(
                "42P07",
                format!("relation \"{}\" already exists", name.name),
            ));
        }
        if self
            .enum_types()
            .resolve(Some("public"), &name.name)
            .is_some()
            || self.enum_types().vector.owns_name(&name.name)
            || (name.name == "hstore" && self.enum_types().hstore.is_some())
        {
            return Err(SqlError::new(
                "42710",
                format!("type \"{}\" already exists", name.name),
            ));
        }
        let mut stored = view_query::StoredQuery::capture(query, self, context)?;
        stored.set_column_names(&aliases)?;
        let mut names = BTreeSet::new();
        for column in stored.columns() {
            if !names.insert(&column.name) {
                return Err(SqlError::new(
                    "42701",
                    format!("column \"{}\" specified more than once", column.name),
                ));
            }
        }
        if let Some(old) = self.views.get(&name.name) {
            let old = view_query::StoredQuery::decode(old.as_bytes())?;
            if stored.columns().len() < old.columns().len() {
                return Err(SqlError::new("42P16", "cannot drop columns from view"));
            }
            for (old, new) in old.columns().iter().zip(stored.columns()) {
                if old.name != new.name {
                    return Err(SqlError::new(
                        "42P16",
                        format!(
                            "cannot change name of view column \"{}\" to \"{}\"",
                            old.name, new.name
                        ),
                    ));
                }
                if old.ty != new.ty {
                    return Err(SqlError::new(
                        "42P16",
                        format!("cannot change data type of view column \"{}\"", old.name),
                    ));
                }
            }
        }
        let definition = String::from_utf8(stored.encode()?)
            .map_err(|_| limit("invalid view query encoding"))?;
        let mut candidate = self.clone();
        if !exists {
            let oid = candidate.reserve_relation_oid()?;
            candidate.relation_oids.insert(name.name.clone(), oid);
        }
        candidate.views.insert(name.name, definition);
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    pub(super) fn drop_view(
        &mut self,
        name: RelationName,
        path: super::super::SearchPath,
    ) -> Result<()> {
        require_writable_with_path(&name, path, "view")?;
        if self.tables.contains_key(&name.name) || self.sequences.contains_key(&name.name) {
            return Err(SqlError::new(
                "42809",
                format!("\"{}\" is not a view", name.name),
            ));
        }
        if !self.views.contains_key(&name.name) {
            return Err(SqlError::new(
                "42P01",
                format!("view \"{name}\" does not exist"),
            ));
        }
        self.require_no_view_dependents(&name.name)?;
        let mut candidate = self.clone();
        candidate.views.remove(&name.name);
        if let Some(oid) = candidate.relation_oids.remove(&name.name) {
            candidate.relation_comments.remove(&oid);
        }
        candidate.description_catalog.take();
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    pub(super) fn require_no_view_dependents(&self, name: &str) -> Result<()> {
        if let Some(oid) = self.relation_oids.get(name) {
            for (view, definition) in &self.views {
                if view_query::StoredQuery::decode(definition.as_bytes())?.depends_on(*oid) {
                    return Err(SqlError::new(
                        "2BP01",
                        format!("cannot drop relation {name} because other objects depend on it"),
                    )
                    .detail(format!("view {view} depends on relation {name}")));
                }
            }
        }
        Ok(())
    }

    pub(super) fn view_bytes(&self) -> usize {
        self.views
            .iter()
            .map(|(name, query)| 512 + name.len() + query.len() * 2)
            .sum()
    }

    pub(super) fn validate_views(&self) -> Result<()> {
        if self.views.len() > MAX_RELATIONS || self.view_bytes() > MAX_BYTES {
            return Err(limit("stored views exceed catalog limits"));
        }
        if !self.views.is_empty() && self.relation_format != Some(1) {
            return Err(limit("stored views require relation identities"));
        }
        for (name, definition) in &self.views {
            if name.is_empty()
                || name.contains('\0')
                || system_catalogs::is_reserved(name)
                || self.tables.contains_key(name)
                || self.sequences.contains_key(name)
                || self.enum_types().resolve(Some("public"), name).is_some()
            {
                return Err(limit("invalid stored view name"));
            }
            let query = view_query::StoredQuery::decode(definition.as_bytes())?;
            let mut names = BTreeSet::new();
            if query.columns().is_empty() || query.columns().len() > MAX_COLUMNS {
                return Err(limit("invalid stored view column count"));
            }
            for column in query.columns() {
                if column.qualifier.is_some()
                    || column.name.is_empty()
                    || column.name.contains('\0')
                    || !names.insert(&column.name)
                    || !column.ty.valid_numeric_modifier()
                    || !self.enum_type_valid(column.ty)
                    || matches!(
                        column.ty,
                        Type::Unknown
                            | Type::Cstring
                            | Type::AnyArray
                            | Type::AnyRange
                            | Type::AnyEnum
                    )
                {
                    return Err(limit("invalid stored view output descriptor"));
                }
            }
            // Preparation validates bindings but never evaluates expressions or rows.
            query.prepare(self, BindingContext::default())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    fn catalog_with_view() -> Catalog {
        let mut catalog = Catalog::default();
        run("CREATE TABLE items (id int, label text)", &mut catalog).unwrap();
        run("INSERT INTO items VALUES (1,'first')", &mut catalog).unwrap();
        install(
            &mut catalog,
            "visible_items",
            "SELECT * FROM items WHERE id > 0",
        );
        catalog
    }

    fn install(catalog: &mut Catalog, name: &str, sql: &str) {
        run(&format!("CREATE VIEW {name} AS {sql}"), catalog).unwrap();
        catalog.validate().unwrap();
    }

    #[test]
    fn replacement_retains_oid_and_requires_unchanged_output_prefix() {
        let mut catalog = catalog_with_view();
        let oid = catalog.relation_oids["visible_items"];
        run(
            "CREATE OR REPLACE VIEW visible_items AS SELECT id,label,1 AS extra FROM items",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(catalog.relation_oids["visible_items"], oid);
        let before = serde_json::to_vec(&catalog).unwrap();
        for (sql, code) in [
            ("CREATE VIEW visible_items AS SELECT 1", "42P07"),
            ("CREATE OR REPLACE VIEW items AS SELECT 1", "42809"),
            (
                "CREATE OR REPLACE VIEW visible_items AS SELECT id,label FROM items",
                "42P16",
            ),
            (
                "CREATE OR REPLACE VIEW visible_items AS SELECT id AS renamed,label,1 AS extra FROM items",
                "42P16",
            ),
            (
                "CREATE OR REPLACE VIEW visible_items AS SELECT id::bigint AS id,label,1 AS extra FROM items",
                "42P16",
            ),
            ("CREATE VIEW bad AS SELECT id,id FROM items", "42701"),
            ("CREATE VIEW bad (a,b) AS SELECT id FROM items", "42601"),
            ("CREATE VIEW bad AS SELECT missing FROM items", "42703"),
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, code, "{sql}");
            assert_eq!(serde_json::to_vec(&catalog).unwrap(), before, "{sql}");
        }
        run("DROP VIEW visible_items", &mut catalog).unwrap();
        run(
            "CREATE VIEW visible_items (renamed) AS SELECT id FROM items",
            &mut catalog,
        )
        .unwrap();
        assert!(catalog.relation_oids["visible_items"] > oid);
        let stored =
            view_query::StoredQuery::decode(catalog.views["visible_items"].as_bytes()).unwrap();
        assert_eq!(stored.columns()[0].name, "renamed");
        assert_eq!(
            stored
                .prepare(&catalog, BindingContext::default())
                .unwrap()
                .execute()
                .unwrap()
                .rows,
            [vec![Value::Integer(1)]]
        );
    }

    #[test]
    fn owned_sequence_dependencies_are_checked_before_any_removal() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE owner (id int)", &mut catalog).unwrap();
        run("CREATE SEQUENCE ids", &mut catalog).unwrap();
        run("ALTER SEQUENCE ids OWNED BY owner.id", &mut catalog).unwrap();
        install(
            &mut catalog,
            "sequence_ref",
            "SELECT 'ids'::regclass AS sequence_id",
        );
        let before = serde_json::to_vec(&catalog).unwrap();
        for sql in ["DROP TABLE owner", "DROP SEQUENCE ids"] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "2BP01");
            assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
        }
    }

    #[test]
    fn catalog_roundtrip_preserves_real_query_and_relation_identity() {
        let catalog = catalog_with_view();
        let encoded = serde_json::to_vec(&catalog).unwrap();
        let recovered: Catalog = serde_json::from_slice(&encoded).unwrap();
        recovered.validate().unwrap();
        assert_eq!(catalog.relation_oids, recovered.relation_oids);
        let identity = recovered
            .relation_identity(&RelationName::new(
                Some("public".into()),
                "visible_items".into(),
            ))
            .unwrap();
        assert_eq!(identity.kind, relation_identity::RelationKind::View);
        let query =
            view_query::StoredQuery::decode(recovered.views["visible_items"].as_bytes()).unwrap();
        let output = query
            .prepare(&recovered, BindingContext::default())
            .unwrap()
            .execute()
            .unwrap();
        assert_eq!(
            output.rows,
            [vec![Value::Integer(1), Value::Text("first".into())]]
        );
        assert!(recovered.metadata_bytes() >= recovered.views["visible_items"].len() * 2);
    }

    #[test]
    fn delta_replay_retains_definition_and_new_base_rows() {
        let before = catalog_with_view();
        let mut after = before.clone();
        run("INSERT INTO items VALUES (2,'second')", &mut after).unwrap();
        let encoded = serde_json::to_vec(&after.delta_from(&before, 1)).unwrap();
        let delta: delta::CatalogDelta = serde_json::from_slice(&encoded).unwrap();
        let recovered = delta.apply(&before).unwrap();
        assert_eq!(recovered.views, before.views);
        let query =
            view_query::StoredQuery::decode(recovered.views["visible_items"].as_bytes()).unwrap();
        let output = query
            .prepare(&recovered, BindingContext::default())
            .unwrap()
            .execute()
            .unwrap();
        assert_eq!(output.rows.len(), 2);
        assert_eq!(
            output.rows[1],
            vec![Value::Integer(2), Value::Text("second".into())]
        );
    }

    #[test]
    fn relation_namespace_and_drop_dependencies_leave_catalog_unchanged() {
        let mut catalog = catalog_with_view();
        let before = serde_json::to_vec(&catalog).unwrap();
        for (sql, code) in [
            ("CREATE TABLE visible_items (id int)", "42P07"),
            ("CREATE SEQUENCE visible_items", "42P07"),
            ("DROP TABLE items", "2BP01"),
            ("DROP TABLE visible_items", "42809"),
            ("DROP SEQUENCE visible_items", "42809"),
            ("SELECT * FROM visible_items", "0A000"),
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, code, "{sql}");
            assert_eq!(serde_json::to_vec(&catalog).unwrap(), before, "{sql}");
        }
    }

    #[test]
    fn recovered_view_metadata_rejects_corruption_and_missing_dependencies() {
        let catalog = catalog_with_view();
        for mutation in 0..5 {
            let mut bad = catalog.clone();
            match mutation {
                0 => {
                    bad.views.insert("visible_items".into(), "{}".into());
                }
                1 => {
                    bad.relation_oids.remove("visible_items");
                }
                2 => {
                    bad.tables.remove("items");
                    bad.relation_oids.remove("items");
                }
                3 => {
                    bad.views
                        .insert("items".into(), bad.views["visible_items"].clone());
                }
                _ => {
                    bad.tables.get_mut("items").unwrap().columns[0].ty = Type::Int8;
                }
            }
            let recovered: Catalog =
                serde_json::from_slice(&serde_json::to_vec(&bad).unwrap()).unwrap();
            assert!(recovered.validate().is_err(), "mutation {mutation}");
        }
        let mut legacy = serde_json::to_value(Catalog::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("views");
        let recovered: Catalog = serde_json::from_value(legacy).unwrap();
        recovered.validate().unwrap();
        assert!(recovered.views.is_empty());
    }
}
