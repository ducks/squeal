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
        if !matches!(cmd, Materialize::Create(_)) && !self.materialized(&key) {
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
            Materialize::Create(query) => {
                let definition =
                    StoredQuery::capture_materialized((*query).clone(), self, context.into())?;
                let out = execute_with_context(
                    Statement::CreateAs(
                        name,
                        vec![],
                        query,
                        crate::sql::parser::Ctas::new(true, false),
                        Vec::new(),
                    ),
                    &mut candidate,
                    context,
                )?;
                candidate.materializations.insert(
                    key,
                    String::from_utf8(definition.encode()?)
                        .map_err(|_| limit("invalid materialized query"))?,
                );
                out
            }
            Materialize::Refresh(concurrent) => {
                // Readers retain their pre-refresh snapshots while the candidate is rebuilt.
                if concurrent
                    && !self.tables[&key]
                        .unique_indexes
                        .iter()
                        .any(|idx| idx.predicate.is_none() && !idx.attributes().contains(&0))
                {
                    return Err(SqlError::new("55000",format!("cannot refresh materialized view \"public.{key}\" concurrently")).hint("Create a unique index with no WHERE clause on one or more columns of the materialized view."));
                }
                let query = StoredQuery::decode(self.materializations[&key].as_bytes())?;
                let plan = query.prepare(self, context.into())?;
                let context = context.with_relations(&plan.relations);
                plan.validate_execution(&[], context)?;
                let mut values = Vec::new();
                let mut bytes = 0;
                plan.visit_rows(&[], context, &mut |row| {
                    bytes += row.iter().map(Value::bytes).sum::<usize>();
                    if values.len() >= MAX_ROWS || bytes > MAX_BYTES {
                        return Err(limit("materialized view result exceeds budget"));
                    }
                    values.push(row.to_vec());
                    Ok(true)
                })?;
                let table = candidate
                    .tables
                    .get_mut(&key)
                    .ok_or_else(|| limit("missing materialized view"))?;
                table.rows = rows::Rows::from(values);
                table.heap = None;
                table.estimated_rows = None;
                table.null_counts = None;
                table.rebuild_indexes()?;
                Output::command("REFRESH MATERIALIZED VIEW")
            }
            Materialize::Drop => {
                candidate.materializations.remove(&key);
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
