use super::*;

pub(super) struct Plan<'a> {
    pub(super) seed: PreparedSelect<'a>,
    pub(super) step: PreparedSelect<'a>,
    all: bool,
}

pub(super) fn prepare<'a>(
    mut query: Select,
    labels: Vec<String>,
    qualifier: String,
    catalog: &'a Catalog,
    context: BindingContext,
) -> Result<SourcePlan<'a>> {
    let (op, term) = query
        .unions
        .pop()
        .ok_or_else(|| SqlError::new("XX000", "missing recursive term"))?;
    let crate::sql::parser::SetOp::Union(all) = op else {
        return Err(SqlError::new("0A000", "recursive terms require UNION"));
    };
    let mut seed = prepare_select_bound(query, catalog, &[], None, context)?;
    let mut columns = seed.describe();
    if labels.len() > columns.len() {
        return Err(SqlError::new(
            "42P10",
            "too many column names for recursive query",
        ));
    }
    for (col, label) in columns.iter_mut().zip(labels) {
        col.name = label;
    }
    let mut step = prepare_select_bound(
        term,
        catalog,
        &[],
        None,
        BindingContext {
            working_columns: &columns,
            ..context
        },
    )?;
    if !step.aggregates.is_empty() {
        return Err(SqlError::new(
            "42P19",
            "aggregate functions are not allowed in a recursive term",
        ));
    }
    if columns.len() != step.projections.len() {
        return Err(SqlError::new(
            "42601",
            "each UNION query must have the same number of columns",
        ));
    }
    for (column, expr) in columns.iter_mut().zip(&step.projections) {
        if column.ty != expr.ty {
            return Err(SqlError::new(
                "42804",
                "recursive UNION requires matching column types",
            ));
        }
        if !matches!(
            column.ty,
            Type::Int2 | Type::Int4 | Type::Int8 | Type::Text | Type::Bool
        ) {
            return Err(SqlError::new("0A000", "unsupported recursive output type"));
        }
        column.qualifier = Some(qualifier.clone());
    }
    seed.relations = Default::default();
    step.relations = Default::default();
    Ok(SourcePlan {
        columns,
        kind: SourceKind::Recursive(Box::new(Plan { seed, step, all })),
    })
}

impl Plan<'_> {
    pub(super) fn rows(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Vec<Vec<Value>>> {
        let mut rows = Vec::new();
        let mut seen = BTreeSet::new();
        let mut bytes = 0;
        let mut start = 0;
        // Only rows admitted in the preceding round are visible to the recursive term.
        for round in 0..=128 {
            let mut next = Vec::new();
            let input = &rows[start..];
            let plan = if round == 0 { &self.seed } else { &self.step };
            plan.visit_rows(
                parameters,
                EvaluationContext {
                    working_rows: Some(input),
                    ..context
                },
                &mut |row| {
                    if !self.all && seen.contains(row) {
                        return Ok(true);
                    }
                    if rows.len() + next.len() >= MAX_ROWS {
                        return Err(limit("recursive row limit exceeded"));
                    }
                    let size =
                        std::mem::size_of_val(row) + row.iter().map(Value::bytes).sum::<usize>();
                    bytes += size * if self.all { 1 } else { 2 };
                    if bytes > MAX_BYTES {
                        return Err(limit("recursive result memory limit exceeded"));
                    }
                    if !self.all {
                        seen.insert(row.to_vec());
                    }
                    next.push(row.to_vec());
                    Ok(true)
                },
            )?;
            if next.is_empty() {
                return Ok(rows);
            }
            start = rows.len();
            rows.extend(next);
        }
        Err(limit("recursive iteration limit exceeded"))
    }
}
