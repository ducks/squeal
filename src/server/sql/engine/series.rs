use super::*;
use crate::sql::numeric;

pub(super) fn plan<'a>(
    alias: String,
    args: Vec<Expr>,
    columns: &[Column],
    context: BindingContext,
) -> Result<SourcePlan<'a>> {
    let invalid = || SqlError::new("42883", "unsupported function signature: generate_series");
    if !(2..=3).contains(&args.len()) {
        return Err(invalid());
    }
    let mut ty = Type::Int4;
    let mut bound = Vec::new();
    for expr in &args {
        let value = bind::bind_with_context(expr, columns, context)?;
        match value.ty.numeric_base() {
            Type::Numeric => ty = Type::Numeric,
            Type::Int8 if ty != Type::Numeric => ty = Type::Int8,
            Type::Int8 | Type::Int4 | Type::Int2 | Type::Unknown => {}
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
        kind: if columns.is_empty() {
            SourceKind::Series(args)
        } else {
            SourceKind::LateralSeries(args)
        },
    })
}

pub(super) fn rows(
    args: &[Bound],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    expand(args, vec![Vec::new()], parameters, context)
}

pub(super) fn expand(
    args: &[Bound],
    inputs: Vec<Vec<Value>>,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    let mut rows = Vec::new();
    let mut bytes = 0;
    for input in inputs {
        let width = input.iter().map(Value::bytes).sum::<usize>();
        visit(
            args,
            &input,
            parameters,
            context,
            MAX_ROWS - rows.len(),
            |value| {
                bytes = write::budget(bytes, width + value.bytes())?;
                let mut row = input.clone();
                row.push(value);
                rows.push(row);
                Ok(())
            },
        )?;
    }
    Ok(rows)
}

pub(super) fn visit(
    args: &[Bound],
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
    max: usize,
    mut emit: impl FnMut(Value) -> Result<()>,
) -> Result<()> {
    let mut values = [Value::Null, Value::Null, Value::Integer(1)];
    for (slot, arg) in values.iter_mut().zip(args) {
        *slot = bind::evaluate(arg, row, parameters, context)?;
    }
    if values.contains(&Value::Null) {
        return Ok(());
    }
    let mut produced = 0;
    let mut push = |value| {
        if produced == max {
            return Err(limit("generate_series row limit exceeded"));
        }
        context.check_timeout()?;
        produced += 1;
        emit(value)
    };
    let zero_step = || SqlError::new("22023", "step size cannot equal zero");
    if args.len() == 2 && args[0].ty == Type::Numeric {
        values[2] = Value::Numeric(numeric::input("1")?);
    }
    match values {
        [
            Value::Integer(mut n),
            Value::Integer(end),
            Value::Integer(step),
        ] => {
            if step == 0 {
                return Err(zero_step());
            }
            while if step > 0 { n <= end } else { n >= end } {
                push(Value::Integer(n))?;
                let Some(next) = n.checked_add(step) else {
                    break;
                };
                n = next;
            }
        }
        [
            Value::Numeric(mut n),
            Value::Numeric(end),
            Value::Numeric(step),
        ] => {
            for (name, value) in [
                ("start value", &n),
                ("stop value", &end),
                ("step size", &step),
            ] {
                if value.is_nan() {
                    return Err(SqlError::new("22023", format!("{name} cannot be NaN")));
                }
                if value.is_infinite() {
                    return Err(SqlError::new("22023", format!("{name} cannot be infinity")));
                }
            }
            let zero = numeric::input("0")?;
            if step == zero {
                return Err(zero_step());
            }
            let ascending = step > zero;
            while if ascending { n <= end } else { n >= end } {
                push(Value::Numeric(n.clone()))?;
                if n == end {
                    break;
                }
                n = n.combine(step.clone(), false)?;
            }
        }
        _ => return Err(SqlError::new("XX000", "invalid series operands")),
    }
    Ok(())
}
