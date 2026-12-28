use super::*;

pub(super) fn plan<'a>(
    alias: String,
    args: Vec<Expr>,
    context: BindingContext,
) -> Result<SourcePlan<'a>> {
    let invalid = || SqlError::new("42883", "unsupported function signature: generate_series");
    if !(2..=3).contains(&args.len()) {
        return Err(invalid());
    }
    let mut ty = Type::Int4;
    let mut bound = Vec::new();
    for expr in &args {
        let value = bind::bind_with_context(expr, &[], context)?;
        match value.ty {
            Type::Int8 => ty = Type::Int8,
            Type::Int4 | Type::Int2 | Type::Unknown => {}
            _ => return Err(invalid()),
        }
        bound.push(value);
    }
    if bound.iter().all(|v| v.ty == Type::Unknown) {
        return Err(SqlError::new(
            "42725",
            "generate_series argument types are ambiguous",
        ));
    }
    let args = bound
        .into_iter()
        .map(|v| bind::coerce(v, ty))
        .collect::<Result<_>>()?;
    Ok(SourcePlan {
        columns: vec![Column {
            qualifier: Some(alias.clone()),
            name: alias,
            ty,
        }],
        kind: SourceKind::Series(args),
    })
}

pub(super) fn rows(
    args: &[Bound],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    let mut rows = Vec::new();
    visit(args, parameters, context, MAX_ROWS, |n| {
        rows.push(vec![Value::Integer(n)]);
        Ok(())
    })?;
    Ok(rows)
}

pub(super) fn visit(
    args: &[Bound],
    parameters: &[Value],
    context: EvaluationContext,
    max: usize,
    mut emit: impl FnMut(i64) -> Result<()>,
) -> Result<()> {
    let mut values = [1_i64; 3];
    let mut null = false;
    for (slot, arg) in values.iter_mut().zip(args) {
        match bind::evaluate(arg, &[], parameters, context)? {
            Value::Null => null = true,
            Value::Integer(n) => *slot = n,
            _ => return Err(SqlError::new("XX000", "invalid integer series operand")),
        }
    }
    if null {
        return Ok(());
    }
    let [mut n, end, step] = values;
    if step == 0 {
        return Err(SqlError::new("22023", "step size cannot equal zero"));
    }
    let mut produced = 0;
    while if step > 0 { n <= end } else { n >= end } {
        if produced == max {
            return Err(limit("generate_series row limit exceeded"));
        }
        context.check_timeout()?;
        emit(n)?;
        produced += 1;
        let Some(next) = n.checked_add(step) else {
            break;
        };
        n = next;
    }
    Ok(())
}
