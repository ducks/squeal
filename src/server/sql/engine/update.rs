use super::*;

pub(super) fn bind(
    assignments: Vec<(String, Expr)>,
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    target_len: usize,
    binding: BindingContext,
) -> Result<Vec<(usize, Bound)>> {
    let mut seen = BTreeSet::new();
    let mut plan = Vec::with_capacity(assignments.len());
    for (name, expr) in assignments {
        let (index, column) = columns[..target_len]
            .iter()
            .enumerate()
            .find(|(_, column)| column.name == name)
            .ok_or_else(|| SqlError::new("42703", format!("column \"{name}\" does not exist")))?;
        if !seen.insert(index) {
            return Err(SqlError::new(
                "42601",
                format!("multiple assignments to same column \"{name}\""),
            ));
        }
        if matches!(expr.kind, super::super::parser::ExprKind::Default) {
            return Err(SqlError::new(
                "0A000",
                "UPDATE SET DEFAULT is not supported",
            ));
        }
        let value = bind::bind_with_aliases(&expr, columns, aliases, binding)?;
        write::validate_assignment(&value, column, expr.position)?;
        plan.push((index, bind::coerce_with_context(value, column.ty, binding)?));
    }
    Ok(plan)
}

pub(super) fn apply(
    assignments: &[(usize, Bound)],
    old: &[Value],
    target_len: usize,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Vec<Value>> {
    let mut row = old[..target_len].to_vec();
    let mut bytes = row.iter().map(Value::bytes).sum::<usize>();
    for (index, expr) in assignments {
        // SET a = b, b = a must see the old values on both sides.
        let value = bind::evaluate(expr, old, parameters, context)?;
        bytes = (bytes - row[*index].bytes())
            .checked_add(value.bytes())
            .filter(|total| *total <= MAX_BYTES)
            .ok_or_else(|| limit("UPDATE row memory limit exceeded"))?;
        row[*index] = value;
    }
    Ok(row)
}
