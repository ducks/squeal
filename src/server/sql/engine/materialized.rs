use super::view_query::StoredQuery;
use super::*;
use crate::sql::parser::Materialize;

impl Catalog {
    pub(in crate::sql) fn materialized(&self, name: &str) -> bool {
        self.materializations.contains_key(name)
    }
    pub(super) fn require_ordinary(&self, name: &str) -> Result<()> {
        if self.materialized(name) {
            return Err(SqlError::new(
                "42809",
                format!("cannot change materialized view \"{name}\""),
            ));
        }
        Ok(())
    }
    pub(super) fn validate_materializations(&self) -> Result<()> {
        if self.unpopulated.len() > self.materializations.len()
            || self.unpopulated.iter().any(|id| {
                !self.materializations.keys().any(|name| {
                    self.relation_oids.get(name) == Some(id)
                        && self.tables.get(name).is_some_and(|t| t.rows.is_empty())
                })
            })
        {
            return Err(limit("invalid unpopulated materialized view"));
        }
        let mut bytes = 0;
        for (name, definition) in &self.materializations {
            bytes += definition.len();
            if bytes > MAX_BYTES {
                return Err(limit("materialized view definitions exceed budget"));
            }
            let table = self
                .tables
                .get(name)
                .ok_or_else(|| limit("missing materialized view"))?;
            let query = StoredQuery::decode(definition.as_bytes())?;
            query.prepare(self, BindingContext::default())?;
            if table.columns.len() != query.columns().len()
                || table
                    .columns
                    .iter()
                    .zip(query.columns())
                    .any(|(a, b)| a.ty != b.ty || a.name != b.name)
            {
                return Err(limit("invalid materialized view columns"));
            }
        }
        Ok(())
    }
    pub(super) fn materialize(
        &mut self,
        name: RelationName,
        cmd: Materialize,
        context: EvaluationContext,
    ) -> Result<Output> {
        require_writable_with_path(&name, context.search_path, "relation")?;
        let context = context.maintenance();
        let mut candidate = self.clone();
        let key = name.name.clone();
        if !matches!(cmd, Materialize::Create(..)) && !self.materialized(&key) {
            if self.relation_oids.contains_key(&key) {
                return Err(SqlError::new(
                    "42809",
                    format!("\"{key}\" is not a materialized view"),
                ));
            }
            return Err(SqlError::new(
                "42P01",
                format!("relation \"{key}\" does not exist"),
            ));
        }
        let result = match cmd {
            Materialize::Create(query, data, aliases, method) => {
                let mut definition =
                    StoredQuery::capture_materialized((*query).clone(), self, context.into())?;
                let out = execute_with_context(
                    Statement::CreateAs(
                        name,
                        aliases.clone(),
                        query,
                        crate::sql::parser::Ctas {
                            method,
                            ..crate::sql::parser::Ctas::new(data, false)
                        },
                        Vec::new(),
                    ),
                    &mut candidate,
                    context,
                )?;
                definition.set_column_names(&aliases)?;
                if !data {
                    candidate.unpopulated.insert(candidate.relation_oids[&key]);
                }
                candidate.materializations.insert(
                    key,
                    String::from_utf8(definition.encode()?)
                        .map_err(|_| limit("invalid materialized query"))?,
                );
                if data {
                    out
                } else {
                    Output::command("CREATE MATERIALIZED VIEW")
                }
            }
            Materialize::Refresh { concurrent, data } => {
                let oid = self.relation_oids[&key];
                if concurrent && self.unpopulated.contains(&oid) {
                    return Err(SqlError::new(
                        "0A000",
                        "CONCURRENTLY cannot be used when the materialized view is not populated",
                    ));
                }
                if concurrent && !data {
                    return Err(SqlError::new(
                        "42601",
                        "CONCURRENTLY and WITH NO DATA options cannot be used together",
                    ));
                }
                // Readers retain their pre-refresh snapshots while the candidate is rebuilt.
                if concurrent
                    && !self.tables[&key].unique_indexes.iter().any(|idx| {
                        !idx.invalid && idx.predicate.is_none() && !idx.attributes().contains(&0)
                    })
                {
                    return Err(SqlError::new("55000",format!("cannot refresh materialized view \"public.{key}\" concurrently")).hint("Create a unique index with no WHERE clause on one or more columns of the materialized view."));
                }
                let mut values = Vec::new();
                if data {
                    candidate.unpopulated.remove(&oid);
                    let query = StoredQuery::decode(self.materializations[&key].as_bytes())?;
                    let plan = query.prepare(self, context.into())?;
                    let context = context.with_relations(&plan.relations);
                    plan.validate_execution(&[], context)?;
                    let mut bytes = 0;
                    plan.visit_rows(&[], context, &mut |row| {
                        bytes += row.iter().map(Value::bytes).sum::<usize>();
                        if values.len() >= MAX_ROWS || bytes > MAX_BYTES {
                            return Err(limit("materialized view result exceeds budget"));
                        }
                        values.push(row.to_vec());
                        Ok(true)
                    })?;
                } else {
                    candidate.unpopulated.insert(oid);
                }
                let table = candidate
                    .tables
                    .get_mut(&key)
                    .ok_or_else(|| limit("missing materialized view"))?;
                table.rows = rows::Rows::from(values);
                table.heap = None;
                table.estimated_rows = None;
                table.null_counts = None;
                table.attribute_stats.clear();
                table.rebuild_indexes()?;
                Output::command("REFRESH MATERIALIZED VIEW")
            }
            Materialize::Drop => {
                candidate.materializations.remove(&key);
                candidate.unpopulated.remove(&self.relation_oids[&key]);
                drop_tables::execute(&mut candidate, &[name], context.search_path)?;
                Output::command("DROP MATERIALIZED VIEW")
            }
        };
        candidate.class_catalog.take();
        candidate.column_catalogs = Default::default();
        candidate.validate()?;
        *self = candidate;
        Ok(result)
    }
}

impl Catalog {
    // Binding and EXPLAIN can use the descriptor even when a refresh has
    // cleared the contents. Only executable scans require populated data.
    pub(super) fn check_populated(&self, plan: &PreparedSelect<'_>) -> Result<()> {
        for source in &plan.plans {
            self.check_source(&source.kind)?;
        }
        for inner in &plan.memberships {
            self.check_populated(inner)?;
        }
        if let Some(tail) = &plan.union {
            for (_, arm) in &tail.arms {
                self.check_populated(arm)?;
            }
        }
        Ok(())
    }

    fn check_source(&self, kind: &SourceKind<'_>) -> Result<()> {
        match kind {
            SourceKind::Table(_, name) | SourceKind::Heap(_, name, _)
                if self.is_unpopulated(name) =>
            {
                let raw = scoped::unpack(name).map_or(name.as_str(), |(_, name)| name);
                Err(SqlError::new(
                    "55000",
                    format!(r#"materialized view "{raw}" has not been populated"#),
                )
                .hint("Use the REFRESH MATERIALIZED VIEW command."))
            }
            SourceKind::Join(a, b, ..) | SourceKind::FullUsing(a, b, ..) => {
                self.check_source(&a.kind)?;
                self.check_source(&b.kind)
            }
            SourceKind::Derived(view, _) | SourceKind::View(view) => self.check_populated(view),
            SourceKind::Sample(plan) => self.check_source(&plan.input),
            SourceKind::Recursive(plan) => {
                self.check_populated(&plan.seed)?;
                self.check_populated(&plan.step)
            }
            _ => Ok(()),
        }
    }

    fn is_unpopulated(&self, key: &str) -> bool {
        self.relation_oids
            .get(key)
            .is_some_and(|oid| self.unpopulated.contains(oid))
    }

    pub(in crate::sql) fn check_copy_source(&self, key: &str, name: &str) -> Result<()> {
        if self.has_view(key) {
            return Err(
                SqlError::new("42809", format!(r#"cannot copy from view "{name}""#))
                    .hint("Try the COPY (SELECT ...) TO variant."),
            );
        }
        if self.is_unpopulated(key) {
            return Err(SqlError::new(
                "0A000",
                format!(r#"cannot copy from unpopulated materialized view "{name}""#),
            )
            .hint("Use the REFRESH MATERIALIZED VIEW command."));
        }
        Ok(())
    }
}
