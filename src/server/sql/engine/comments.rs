use super::*;

const MAX_COMMENT_BYTES: usize = 64 * 1024;
const MAX_COMMENTS: usize = 4096;

impl Catalog {
    pub(super) fn constraint_comments(&self) -> impl Iterator<Item = (u32, &str)> {
        self.descriptors()
            .map(|(_, table)| table)
            .flat_map(|t| t.constraint_oids.values())
            .filter_map(|id| id.comment.as_deref().map(|text| (id.oid, text)))
    }

    pub(super) fn object_comments(&self) -> impl Iterator<Item = (u32, u32, &str)> {
        self.constraint_comments()
            .map(|(oid, text)| (2606, oid, text))
            .chain(
                self.statistics
                    .iter()
                    .filter_map(|(&oid, s)| Some((3381, oid, s.comment.as_deref()?))),
            )
    }
    pub(super) fn comment_bytes(&self) -> usize {
        // Charge the builtin rows once when the static catalog cannot be shared.
        // The extension registry reserves them if it already needs a copy.
        let builtin = if (!self.relation_comments.is_empty()
            || self.object_comments().next().is_some())
            && !self.enum_types().has_extension_catalog()
        {
            builtin_description_cache_bytes()
        } else {
            0
        };
        builtin
            + self
                .object_comments()
                .map(|(_, _, text)| (512 + text.len()) * 4)
                .sum::<usize>()
            + self
                .relation_comments
                .values()
                .map(|comments| {
                    256 + comments
                        .values()
                        .map(|text| (512 + text.len()) * 4)
                        .sum::<usize>()
                })
                .sum::<usize>()
    }

    pub(super) fn validate_comments(&self) -> Result<()> {
        let mut count = 0;
        for (_, _, text) in self.object_comments() {
            count += 1;
            if count > MAX_COMMENTS
                || text.is_empty()
                || text.len() > MAX_COMMENT_BYTES
                || text.contains('\0')
            {
                return Err(limit("invalid stored object comment"));
            }
        }
        for (oid, comments) in &self.relation_comments {
            let types = self.enum_types();
            let name = self
                .relation_oids
                .iter()
                .find_map(|(name, id)| (*id == *oid).then_some(name));
            let width =
                if types.base.composites.contains_key(oid) && types.definitions.contains_key(oid) {
                    0
                } else if let Some(fields) = types.definitions.iter().find_map(|(id, d)| {
                    (d.relation == Some(*oid))
                        .then(|| types.base.composites.get(id))
                        .flatten()
                }) {
                    if comments.contains_key(&0) {
                        return Err(limit("invalid composite attribute number"));
                    }
                    fields.len()
                } else if let Some(name) = name {
                    if let Some(table) = self.descriptor(name) {
                        table.attribute_count()
                    } else if let Some(view) = self.views.get(name) {
                        view_query::StoredQuery::decode(view.as_bytes())?
                            .columns()
                            .len()
                    } else if self
                        .tables
                        .values()
                        .any(|t| t.index_names().any(|i| i == name))
                    {
                        0
                    } else {
                        return Err(limit("stored comment references unsupported relation kind"));
                    }
                } else {
                    return Err(limit("stored comment references missing relation identity"));
                };
            count += comments.len();
            if comments.is_empty()
                || count > MAX_COMMENTS
                || comments.iter().any(|(attribute, text)| {
                    *attribute as usize > width
                        || name
                            .and_then(|key| self.tables.get(key))
                            .is_some_and(|table| {
                                table
                                    .dropped_slots
                                    .iter()
                                    .any(|slot| slot.slot + 1 == *attribute as usize)
                            })
                        || text.is_empty()
                        || text.len() > MAX_COMMENT_BYTES
                        || text.contains('\0')
                })
            {
                return Err(limit("invalid stored relation comment"));
            }
        }
        Ok(())
    }

    pub(super) fn comment_relation(
        &mut self,
        name: RelationName,
        column: Option<String>,
        comment: Option<String>,
        path: super::super::SearchPath,
        view: bool,
    ) -> Result<()> {
        require_writable_with_path(&name, path, "table")?;
        if let Some(col) = &column
            && let Some(id) = self.enum_types().resolve(None, &name.name)
            && let Some(fields) = self.enum_types().base.composites.get(&id)
            && let Some(rel) = self.enum_types().definitions[&id].relation
        {
            let index = fields.iter().position(|(n, _)| n == col).ok_or_else(|| {
                SqlError::new(
                    "42703",
                    format!(
                        r#"column "{col}" of relation "{}" does not exist"#,
                        name.name
                    ),
                )
            })?;
            return self.set_comment(rel, index as u32 + 1, comment);
        }
        let is_view = self.views.contains_key(&name.name);
        if (view
            && !is_view
            && (self.tables.contains_key(&name.name) || self.sequences.contains_key(&name.name)))
            || (!view && column.is_none() && is_view)
        {
            let kind = if view { "view" } else { "table" };
            return Err(SqlError::new(
                "42809",
                format!("\"{}\" is not a {kind}", name.name),
            ));
        }
        if self.sequences.contains_key(&name.name) {
            return Err(SqlError::new(
                "0A000",
                "comments on sequence relations are not supported",
            ));
        }
        let columns = if let Some(definition) = self.views.get(&name.name) {
            view_query::StoredQuery::decode(definition.as_bytes())?
                .columns()
                .to_vec()
        } else {
            table(self, &name)?.columns.clone()
        };
        let attribute = match column {
            None => 0,
            Some(column) => columns
                .iter()
                .position(|c| c.name == column)
                .map(|index| {
                    self.tables
                        .get(&name.name)
                        .map_or(index, |t| t.physical_slot(index)) as u32
                        + 1
                })
                .ok_or_else(|| {
                    SqlError::new(
                        "42703",
                        format!(
                            "column \"{column}\" of relation \"{}\" does not exist",
                            name.name
                        ),
                    )
                })?,
        };
        let oid = self.relation_identity(&name)?.oid;
        self.set_comment(oid, attribute, comment)
    }

    pub(super) fn set_comment(
        &mut self,
        oid: u32,
        attribute: u32,
        comment: Option<String>,
    ) -> Result<()> {
        let comment = comment.filter(|text| !text.is_empty());
        let mut candidate = self.clone();
        if let Some(comment) = comment {
            if comment.len() > MAX_COMMENT_BYTES || comment.contains('\0') {
                return Err(limit("invalid or oversized relation comment"));
            }
            candidate
                .relation_comments
                .entry(oid)
                .or_default()
                .insert(attribute, comment);
        } else if let Some(comments) = candidate.relation_comments.get_mut(&oid) {
            comments.remove(&attribute);
            if comments.is_empty() {
                candidate.relation_comments.remove(&oid);
            }
        }
        candidate.validate()?;
        self.relation_comments = candidate.relation_comments;
        self.description_catalog.take();
        Ok(())
    }

    pub(super) fn descriptions(&self) -> Table {
        let mut result = system_catalogs::descriptions(self.enum_types());
        result.rows.extend(
            self.object_comments()
                .map(|(class, oid, text)| {
                    vec![
                        Value::Integer(oid.into()),
                        Value::Integer(class.into()),
                        Value::Integer(0),
                        Value::Text(text.into()),
                    ]
                })
                .collect(),
        );
        result.rows.extend(
            self.relation_comments
                .iter()
                .flat_map(|(oid, comments)| {
                    comments.iter().map(|(attribute, text)| {
                        vec![
                            Value::Integer(i64::from(*oid)),
                            Value::Integer(
                                if self.enum_types().base.composites.contains_key(oid) {
                                    1247
                                } else {
                                    1259
                                },
                            ),
                            Value::Integer(i64::from(*attribute)),
                            Value::Text(text.clone()),
                        ]
                    })
                })
                .collect(),
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    #[test]
    fn comments_are_identity_bound_and_clear_with_empty_or_null() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE notes (id int, body text)", &mut catalog).unwrap();
        run("COMMENT ON TABLE notes IS 'table'", &mut catalog).unwrap();
        run("COMMENT ON COLUMN notes.body IS 'column'", &mut catalog).unwrap();
        let oid = catalog.relation_oids["notes"];
        assert_eq!(catalog.relation_comments[&oid][&0], "table");
        assert_eq!(catalog.relation_comments[&oid][&2], "column");
        run("COMMENT ON TABLE notes IS ''", &mut catalog).unwrap();
        assert!(!catalog.relation_comments[&oid].contains_key(&0));
        run("COMMENT ON COLUMN notes.body IS NULL", &mut catalog).unwrap();
        assert!(catalog.relation_comments.is_empty());
        run("COMMENT ON TABLE notes IS 'old identity'", &mut catalog).unwrap();
        run("DROP TABLE notes", &mut catalog).unwrap();
        run("CREATE TABLE notes (id int, body text)", &mut catalog).unwrap();
        assert_ne!(catalog.relation_oids["notes"], oid);
        assert!(catalog.relation_comments.is_empty());
    }

    #[test]
    fn invalid_targets_and_payloads_do_not_mutate_metadata() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE notes (id int)", &mut catalog).unwrap();
        run("COMMENT ON TABLE notes IS 'kept'", &mut catalog).unwrap();
        let before = serde_json::to_vec(&catalog).unwrap();
        for (sql, code) in [
            ("COMMENT ON TABLE absent IS NULL", "42P01"),
            ("COMMENT ON COLUMN notes.absent IS NULL", "42703"),
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, code);
        }
        assert_eq!(
            run(
                &format!(
                    "COMMENT ON TABLE notes IS '{}'",
                    "x".repeat(MAX_COMMENT_BYTES + 1)
                ),
                &mut catalog
            )
            .err()
            .unwrap()
            .code,
            "54000"
        );
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }

    #[test]
    fn description_snapshots_keep_comments_and_charge_their_payload() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE notes (id int)", &mut catalog).unwrap();
        run("COMMENT ON TABLE notes IS 'before'", &mut catalog).unwrap();
        let Statement::Select(select) = crate::sql::parser::parse(
            "SELECT description FROM pg_description WHERE classoid=1259::oid",
        )
        .unwrap() else {
            panic!("expected select")
        };
        let snapshot = catalog.snapshot_for_select(&select, MAX_BYTES).unwrap();
        assert!(
            catalog
                .snapshot_for_select(&select, snapshot.payload_bytes() - 1)
                .is_err()
        );
        run("COMMENT ON TABLE notes IS 'after'", &mut catalog).unwrap();
        assert_eq!(
            prepare_select(select.clone(), snapshot.catalog())
                .unwrap()
                .execute()
                .unwrap()
                .rows,
            [vec![Value::Text("before".into())]]
        );
        assert_eq!(
            prepare_select(select, &catalog)
                .unwrap()
                .execute()
                .unwrap()
                .rows,
            [vec![Value::Text("after".into())]]
        );
    }

    #[test]
    fn recovery_rejects_orphan_attribute_and_payload_corruption() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE notes (id int)", &mut catalog).unwrap();
        run("COMMENT ON COLUMN notes.id IS 'retained'", &mut catalog).unwrap();
        let oid = catalog.relation_oids["notes"];
        let restored: Catalog =
            serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
        restored.validate().unwrap();
        for (bad_oid, attribute, text) in [
            (oid + 1, 1, "bad"),
            (oid, 2, "bad"),
            (oid, 0, ""),
            (oid, 0, "bad\0comment"),
        ] {
            let mut bad = catalog.clone();
            bad.relation_comments
                .insert(bad_oid, BTreeMap::from([(attribute, text.into())]));
            assert!(bad.validate().is_err());
        }
        let mut legacy = serde_json::to_value(Catalog::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("relation_comments");
        let legacy: Catalog = serde_json::from_value(legacy).unwrap();
        legacy.validate().unwrap();
        assert!(legacy.relation_comments.is_empty());
        let table = restored.descriptions();
        assert!(restored.comment_bytes() >= table.metadata_bytes() + table.rows.bytes());
    }
}
