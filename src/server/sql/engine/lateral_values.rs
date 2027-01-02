//! Correlated VALUES in a comma-separated FROM list.
use super::*;

// Qualifiers and columns are independent. A real zero-column
// relation expands to no fields while still contributing input rows.
pub(super) fn expand_stars(
    query: &mut Select,
    columns: &[Column],
    qualifiers: &BTreeSet<String>,
    system: &BTreeSet<usize>,
) -> Result<()> {
    use crate::sql::parser::ExprKind;
    let mut width = None;
    for items in std::iter::once(&mut query.items)
        .chain(query.unions.iter_mut().map(|(_, arm)| &mut arm.items))
    {
        let mut fields = Vec::new();
        for item in std::mem::take(items) {
            if let Item::Expr(
                Expr {
                    kind: ExprKind::WholeRow(name),
                    position,
                },
                _,
            ) = item
            {
                if !qualifiers.contains(&name) {
                    return Err(SqlError::new(
                        "42P01",
                        format!(r#"missing FROM-clause entry for table "{name}""#),
                    )
                    .at(position));
                }
                for (slot, (i, column)) in columns
                    .iter()
                    .enumerate()
                    .filter(|(_, col)| col.qualifier.as_ref() == Some(&name))
                    .enumerate()
                {
                    if !system.contains(&i) {
                        fields.push(Item::Expr(
                            Expr {
                                kind: ExprKind::Attribute(name.clone(), slot, column.ty),
                                position,
                            },
                            None,
                        ));
                    }
                }
            } else {
                fields.push(item)
            }
            if fields.len() + columns.len() > MAX_SOURCE_COLUMNS {
                return Err(limit("cross join column limit exceeded"));
            }
        }
        if width.is_some_and(|n| n != fields.len()) {
            return Err(SqlError::new(
                "42601",
                "VALUES lists must all be the same length",
            ));
        }
        width = Some(fields.len());
        *items = fields;
    }
    Ok(())
}

pub(super) fn plan<'a>(
    query: Select,
    alias: Option<String>,
    labels: Vec<String>,
    preceding: &[Column],
    context: BindingContext,
) -> Result<SourcePlan<'a>> {
    let width = query.items.len();
    if preceding.len() + width > MAX_SOURCE_COLUMNS {
        return Err(limit("cross join column limit exceeded"));
    }
    // The parser stores each VALUES row as an arm of UNION ALL. Resolve a
    // column across all arms before returning to row-major evaluation order.
    let mut columns = Vec::with_capacity(width);
    let mut rows = vec![Vec::new(); 1 + query.unions.len()];
    for index in 0..width {
        let mut args = Vec::with_capacity(rows.len());
        let mut positions = Vec::with_capacity(rows.len());
        for arm in std::iter::once(&query).chain(query.unions.iter().map(|(_, arm)| arm)) {
            let Some(Item::Expr(expr, _)) = arm.items.get(index) else {
                return Err(SqlError::new("0A000", "unsupported lateral VALUES row"));
            };
            let bound = bind::bind_with_context(expr, preceding, context)?;
            if bind::volatile(&bound) {
                return Err(SqlError::new(
                    "0A000",
                    "volatile VALUES expressions are unsupported",
                ));
            }
            args.push(bound);
            positions.push(expr.position);
        }
        let (ty, coerced) = bind::common_type(args, &positions, "VALUES", context)?;
        for (row, expr) in rows.iter_mut().zip(coerced) {
            row.push(expr);
        }
        columns.push(Column {
            name: format!("column{}", index + 1),
            qualifier: None,
            ty,
        });
    }
    label_derived(&mut columns, &alias, labels)?;
    Ok(SourcePlan {
        columns,
        kind: SourceKind::LateralValues(rows),
    })
}

pub(super) fn expand(
    values: &[Vec<Bound>],
    inputs: Vec<Vec<Value>>,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    if inputs.len().saturating_mul(values.len()) > MAX_ROWS {
        return Err(limit("cross join row limit exceeded"));
    }
    let mut results = Vec::new();
    let mut bytes = 0;
    for input in inputs {
        let width = input.iter().map(Value::bytes).sum::<usize>();
        for expressions in values {
            context.check_timeout()?;
            bytes = write::budget(bytes, width)?;
            let mut row = input.clone();
            for expression in expressions {
                let value = bind::evaluate(expression, &input, parameters, context)?;
                bytes = write::budget(bytes, value.bytes())?;
                row.push(value);
            }
            results.push(row);
        }
    }
    Ok(results)
}
