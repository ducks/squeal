use super::*;

impl Catalog {
    fn rebuild_leaves(&self, root: &str, index: bool) -> Result<Vec<RelationName>> {
        let mut edges: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        if index {
            for (child, parent) in &self.partitions.indexes {
                edges.entry(parent).or_default().push(child);
            }
        } else {
            for (child, (parent, ..)) in &self.partitions.children {
                edges.entry(parent).or_default().push(child);
            }
        }
        let mut queue = std::collections::VecDeque::from([root]);
        let mut seen = BTreeSet::new();
        let mut targets = Vec::new();
        while let Some(key) = queue.pop_front() {
            if !seen.insert(key) {
                return Err(limit("partition rebuild cycle"));
            }
            if let Some(children) = edges.get(key) {
                queue.extend(children.iter().copied());
            } else if !(if index {
                self.partitioned_index(key)
            } else {
                self.partitioned(key)
            }) {
                targets.push(RelationName::new(None, key.to_owned()));
            }
        }
        Ok(targets)
    }

    pub(super) fn reindex_index(
        &mut self,
        name: RelationName,
        concurrent: bool,
        context: EvaluationContext,
        notices: &mut Vec<SqlError>,
    ) -> Result<Output> {
        require_writable_with_path(&name, context.search_path, "relation")?;
        let targets = if self.partitioned_index(&name.name) {
            self.rebuild_leaves(&name.name, true)?
        } else {
            vec![name]
        };
        for target in targets {
            context.check_timeout()?;
            index_effects::run(self, &target.name, false, context, notices)?;
            if concurrent {
                self.rebuild_single_index(&target, context)?
            } else {
                gin_array::maintain(self, target, None, context.maintenance())?;
            }
        }
        Ok(Output::command("REINDEX"))
    }

    pub(in crate::sql) fn reindex_table(
        &mut self,
        name: RelationName,
        concurrent: bool,
        verbose: bool,
        context: EvaluationContext,
        notices: &mut Vec<SqlError>,
    ) -> Result<Output> {
        require_writable_with_path(&name, context.search_path, "relation")?;
        if self.relation_identity(&name)?.kind != relation_identity::RelationKind::Table {
            return Err(SqlError::new(
                "42809",
                format!(r#""{}" is not a table or materialized view"#, name.name),
            ));
        }

        let targets = if self.partitioned(&name.name) {
            self.rebuild_leaves(&name.name, false)?
        } else {
            vec![name]
        };
        for target in targets {
            context.check_timeout()?;
            let table = table_with_path(self, &target, context.search_path)?;
            let toast = table.options.as_ref().and_then(|o| o.toast_oid);
            let empty = toast.is_none()
                && table.index_names().all(|index| {
                    concurrent
                        && table
                            .unique_indexes
                            .iter()
                            .any(|idx| idx.invalid && idx.name == index)
                });
            let label = crate::sql::relation::unqualified(&target.name).to_owned();
            if verbose {
                for index in table.index_names() {
                    let mut info = SqlError::new(
                        "00000",
                        format!(
                            "index \"{}\" was reindexed",
                            crate::sql::relation::unqualified(index)
                        ),
                    );
                    info.info = true;
                    notices.push(info);
                }
            }
            index_effects::run(self, &target.name, true, context, notices)?;
            self.reindex_heap(target, concurrent, context, notices)?;
            if empty {
                let reason = if concurrent {
                    "has no indexes that can be reindexed concurrently"
                } else {
                    "has no indexes to reindex"
                };
                notices.push(SqlError::new(
                    "00000",
                    format!(r#"table "{label}" {reason}"#),
                ));
            }
        }
        Ok(Output::command("REINDEX"))
    }

    fn reindex_heap(
        &mut self,
        name: RelationName,
        concurrent: bool,
        context: EvaluationContext,
        notices: &mut Vec<SqlError>,
    ) -> Result<()> {
        let mut table = table_with_path(self, &name, context.search_path)?.clone();
        if !concurrent {
            for i in 0..table.unique_indexes.len() {
                if table.unique_indexes[i].invalid {
                    table.unique_indexes[i].invalid = false;
                    let idx = &table.unique_indexes[i];
                    idx.keys(&table)
                        .map_err(|e| index::build_error(e, &idx.name))?;
                }
            }
        }
        table.rebuild_with_context(context.maintenance())?;
        if concurrent {
            // The replacement indexes have new identities but retain their comments.
            for index in table.index_names() {
                if table.exclusion_index(index) {
                    let schema = name.schema.as_deref().unwrap_or("public");
                    let mut warning = SqlError::new(
                        "0A000",
                        format!(
                            "cannot reindex exclusion constraint index \"{schema}.{index}\" concurrently, skipping"
                        ),
                    );
                    warning.warning = true;
                    notices.push(warning);
                    continue;
                }
                if table
                    .unique_indexes
                    .iter()
                    .any(|idx| idx.invalid && idx.name == index)
                {
                    let schema = name.schema.as_deref().unwrap_or("public");
                    let mut warning = SqlError::new(
                        "55000",
                        format!("skipping reindex of invalid index \"{schema}.{index}\""),
                    )
                    .hint("Use DROP INDEX or REINDEX INDEX.");
                    warning.warning = true;
                    notices.push(warning);
                    continue;
                }
                self.replace_index_identity(index)?;
            }
            // Self-references were updated on the catalog copy.
            table
                .foreign_keys
                .clone_from(&self.tables[&name.name].foreign_keys);
        } else {
            for index in table.index_names() {
                self.rewrite_index_node(index)?;
            }
        }
        if let Some(options) = table
            .options
            .as_mut()
            .filter(|opts| opts.toast_index.is_some())
        {
            if concurrent {
                options.toast_index = Some(self.reserve_relation_oid()?);
                options.toast_node = None;
                self.column_catalogs = Default::default();
            } else {
                options.toast_node = Some(self.reserve_relation_oid()?);
            }
            self.class_catalog.take();
        }
        self.tables.insert(name.name, table);
        self.validate()?;
        Ok(())
    }
}
