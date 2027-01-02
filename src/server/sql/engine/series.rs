use super::*;
use crate::sql::{clock_types, discovery::Kind as Scalar, numeric, timezone::TimeZone};

pub(super) fn plan<'a>(
    alias: String,
    args: Vec<Expr>,
    columns: &[Column],
    context: BindingContext,
) -> Result<SourcePlan<'a>> {
    let invalid = || SqlError::new("42883", "unsupported function signature: generate_series");
    if !(2..=4).contains(&args.len()) {
        return Err(invalid());
    }
    let bound = args
        .iter()
        .map(|expr| bind::bind_with_context(expr, columns, context))
        .collect::<Result<Vec<_>>>()?;
    if bound.len() < 4 && bound.iter().all(|v| v.ty == Type::Unknown) {
        return Err(SqlError::new(
            "42725",
            "generate_series argument types are ambiguous",
        ));
    }
    let ty = if bound.len() == 4
        || bound
            .get(2)
            .is_some_and(|v| v.ty.base_type() == clock_types::INTERVAL)
        || bound[..2]
            .iter()
            .any(|v| matches!(v.ty, Type::Timestamp(_) | Type::Timestamptz(_) | Type::Date))
    {
        if bound.len() < 3
            || !bound[..2].iter().all(|v| {
                matches!(
                    v.ty,
                    Type::Timestamp(_) | Type::Timestamptz(_) | Type::Date | Type::Unknown
                )
            })
            || !matches!(
                bound[2].ty.base_type(),
                Type::Scalar(Scalar::Interval) | Type::Unknown
            )
            || bound.get(3).is_some_and(|v| {
                !matches!(
                    v.ty,
                    Type::Unknown | Type::Text | Type::Name | Type::Varchar(_)
                )
            })
        {
            return Err(invalid());
        }
        if bound.len() == 3
            && bound[..2]
                .iter()
                .any(|v| matches!(v.ty, Type::Timestamp(_)))
            && !bound[..2]
                .iter()
                .any(|v| matches!(v.ty, Type::Timestamptz(_)))
        {
            Type::Timestamp(None)
        } else {
            Type::Timestamptz(None)
        }
    } else {
        let mut ty = Type::Int4;
        for value in &bound {
            match value.ty.numeric_base() {
                Type::Numeric => ty = Type::Numeric,
                Type::Int8 if ty != Type::Numeric => ty = Type::Int8,
                Type::Int8 | Type::Int4 | Type::Int2 | Type::Unknown => {}
                _ => return Err(invalid()),
            }
        }
        ty
    };
    let args = bound
        .into_iter()
        .enumerate()
        .map(|(index, v)| {
            let target = match index {
                2 if matches!(ty, Type::Timestamp(_) | Type::Timestamptz(_)) => {
                    clock_types::INTERVAL
                }
                3 => Type::Text,
                _ => ty,
            };
            bind::coerce_with_context(v, target, context)
        })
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
    visit_until(args, row, parameters, context, max, |value| {
        emit(value)?;
        Ok(true)
    })
}

pub(super) fn visit_until(
    args: &[Bound],
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
    max: usize,
    mut emit: impl FnMut(Value) -> Result<bool>,
) -> Result<()> {
    let mut values = [Value::Null, Value::Null, Value::Integer(1)];
    for (slot, arg) in values.iter_mut().zip(args) {
        *slot = bind::evaluate(arg, row, parameters, context)?;
    }
    let explicit = args
        .get(3)
        .map(|arg| bind::evaluate(arg, row, parameters, context))
        .transpose()?;
    if values.contains(&Value::Null) || explicit == Some(Value::Null) {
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
                if !push(Value::Integer(n))? {
                    break;
                }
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
                if !push(Value::Numeric(n.clone()))? || n == end {
                    break;
                }
                n = n.combine(step.clone(), false)?;
            }
        }
        [
            Value::Timestamp(mut current),
            Value::Timestamp(end),
            Value::Scalar(Scalar::Interval, text),
        ]
        | [
            Value::Timestamptz(mut current),
            Value::Timestamptz(end),
            Value::Scalar(Scalar::Interval, text),
        ] => {
            let zoned = matches!(args[0].ty, Type::Timestamptz(_));
            let zone = if zoned {
                crate::sql::zone_call::optional_zone(explicit.as_ref(), context)?
            } else {
                TimeZone::Utc
            };
            if text.ends_with("infinity") {
                return Err(SqlError::new("22023", "step size cannot be infinite"));
            }
            let parts @ (months, days, micros) = clock_types::interval_parts(&text)?;
            // Interval comparison counts a month as 30 days. Actual stepping
            // uses the calendar, including month-end clipping on each advance.
            let sign =
                (i128::from(months) * 30 + i128::from(days)) * 86_400_000_000 + i128::from(micros);
            if sign == 0 {
                return Err(zero_step());
            }
            while if sign > 0 {
                current <= end
            } else {
                current >= end
            } {
                // PostgreSQL computes the successor before returning a row,
                // including the last row, so overflow remains observable.
                let next = clock_types::shift_parts(current, parts, zone)?;
                if !push(if zoned {
                    Value::Timestamptz(current)
                } else {
                    Value::Timestamp(current)
                })? {
                    break;
                }
                current = next;
            }
        }
        _ => return Err(SqlError::new("XX000", "invalid series operands")),
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub(in crate::sql) struct Collect {
    bounds: Vec<Bound>,
    projection: Bound,
    element: crate::sql::array::Element,
}

impl Collect {
    pub(in crate::sql) fn bind(
        alias: String,
        bounds: Vec<Expr>,
        value: &Expr,
        columns: &[Column],
        context: BindingContext,
    ) -> Result<(Self, Type)> {
        let source = plan(alias, bounds, columns, context)?;
        let (SourceKind::Series(bounds) | SourceKind::LateralSeries(bounds)) = source.kind else {
            unreachable!()
        };
        let mut scope = columns.to_vec();
        scope.extend(source.columns);
        let projection = bind::bind_with_context(value, &scope, context)?;
        let element = crate::sql::array::Element::from_type(projection.ty)
            .ok_or_else(|| SqlError::new("0A000", "unsupported series aggregate type"))?;
        Ok((
            Self {
                bounds,
                projection,
                element,
            },
            Type::Array(element),
        ))
    }

    pub(in crate::sql) fn evaluate(
        &self,
        args: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        use crate::sql::array::{Array, Dimension};
        let mut values = Vec::new();
        let mut bytes = 0;
        let mut scope = args.to_vec();
        visit(&self.bounds, args, args, context, MAX_ROWS, |value| {
            scope.push(value);
            let output = bind::evaluate(&self.projection, &scope, args, context)?;
            scope.pop();
            bytes = write::budget(bytes, output.bytes() + std::mem::size_of::<Value>())?;
            values.push(output);
            Ok(())
        })?;
        if values.is_empty() {
            return Ok(Value::Null);
        }
        let array = Array {
            element: self.element,
            dimensions: vec![Dimension {
                lower: 1,
                length: values.len(),
            }],
            values,
        };
        if !crate::sql::array::valid(&array, self.element) {
            return Err(limit("invalid series result array"));
        }
        Ok(Value::Array(Box::new(array)))
    }
}
