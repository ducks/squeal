use super::{BindingContext, Bound, Kind, coerce_with_context, evaluate};
use crate::sql::{
    clock_types::{self, INTERVAL},
    date,
    discovery::Kind::Time,
    timestamp,
    types::*,
};

pub(super) fn clock(ty: Type) -> bool {
    matches!(ty.base_type(), Type::Scalar(Time) | Type::Timetz(_))
}

pub(super) fn combine(date: Bound, time: Bound, subtract: bool, position: usize) -> Result<Bound> {
    let op = if subtract { "-" } else { "+" };
    let ty = match time.ty.base_type() {
        Type::Timetz(_) if !subtract => Type::Timestamptz(None),
        Type::Scalar(Time) => Type::Timestamp(None),
        ty => {
            let message = format!("operator does not exist: date {op} {}", ty.display_name());
            return Err(SqlError::new("42883", message).at(position).hint(
                "No operator matches the given name and argument types. You might need to add explicit type casts.",
            ));
        }
    };
    Ok(Bound {
        kind: Kind::Binary(op.into(), Box::new(date), Box::new(time)),
        ty,
        label: "?column?".into(),
    })
}

pub(super) fn combine_values(date: Value, time: Value, subtract: bool) -> Result<Value> {
    let (d, delta, utc) = match (date, time) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (Value::Date(d), Value::Scalar(Time, t)) => (d, clock_types::hash_micros(Time, &t)?, false),
        (Value::Date(d), Value::Timetz(t)) => (d, t.micros - i64::from(t.east) * 1_000_000, true),
        _ => return Err(SqlError::new("XX000", "invalid date and clock operands")),
    };
    let midnight = date::to_timestamp(d)?;
    let value = if matches!(midnight, i64::MIN | i64::MAX) {
        midnight
    } else {
        midnight
            .checked_add(if subtract { -delta } else { delta })
            .filter(|t| timestamp::valid_input(*t) && !matches!(*t, i64::MIN | i64::MAX))
            .ok_or_else(|| SqlError::new("22008", "timestamp out of range"))?
    };
    Ok(if utc {
        Value::Timestamptz(value)
    } else {
        Value::Timestamp(value)
    })
}

pub(super) fn bind(
    mut left: Bound,
    mut right: Bound,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let invalid =
        || SqlError::new("42883", "OVERLAPS requires compatible temporal operands").at(position);
    let mut common = Type::Unknown;
    for bound in [&left, &right] {
        let Kind::Row(fields) = &bound.kind else {
            return Err(invalid());
        };
        if fields.len() != 2 {
            return Err(
                SqlError::new("42601", "OVERLAPS requires two parameters on each side")
                    .at(position),
            );
        }
        for (i, field) in fields.iter().enumerate() {
            let ty = match field.ty.base_type() {
                Type::Date | Type::Timestamp(_) => Type::Timestamp(None),
                Type::Timestamptz(_) => Type::Timestamptz(None),
                Type::Timetz(_) => Type::Timetz(None),
                Type::Scalar(Time) => Type::Scalar(Time),
                INTERVAL if i == 1 => continue,
                Type::Unknown => continue,
                _ => return Err(invalid()),
            };
            common = match (common, ty) {
                (Type::Unknown, _) => ty,
                (Type::Timestamp(_), Type::Timestamptz(_))
                | (Type::Timestamptz(_), Type::Timestamp(_)) => Type::Timestamptz(None),
                (a, b) if a == b => ty,
                _ => return Err(invalid()),
            };
        }
    }
    if common == Type::Unknown {
        return Err(invalid());
    }
    for bound in [&mut left, &mut right] {
        let Kind::Row(fields) = &mut bound.kind else {
            unreachable!()
        };
        *fields = std::mem::take(fields)
            .into_iter()
            .map(|f| {
                let ty = if f.ty.base_type() == INTERVAL {
                    INTERVAL
                } else {
                    common
                };
                coerce_with_context(f, ty, context)
            })
            .collect::<Result<_>>()?;
    }
    Ok(Bound {
        kind: Kind::Binary("overlaps".into(), Box::new(left), Box::new(right)),
        ty: Type::Bool,
        label: "overlaps".into(),
    })
}

// Normalize each pair exactly once, so volatile starting expressions are not
// evaluated a second time when a duration is converted to an absolute end.
pub(super) fn overlaps(
    a: &Bound,
    b: &Bound,
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let pair = |bound: &Bound| -> Result<(Value, Value)> {
        let Kind::Row(fields) = &bound.kind else {
            unreachable!()
        };
        let mut start = evaluate(&fields[0], row, parameters, context)?;
        let mut end = evaluate(&fields[1], row, parameters, context)?;
        if fields[1].ty == INTERVAL {
            end = clock_types::apply_interval(start.clone(), end, false, context.timezone)?;
        }
        if start == Value::Null || (end != Value::Null && start > end) {
            std::mem::swap(&mut start, &mut end);
        }
        Ok((start, end))
    };
    let (mut first, mut second) = (pair(a)?, pair(b)?);
    if first.0 == Value::Null || second.0 == Value::Null {
        return Ok(Value::Null);
    }
    if first.0 > second.0 {
        std::mem::swap(&mut first, &mut second);
    }
    // A known start inside the earlier range establishes an overlap even
    // with a missing end. Equal starts need both endpoints for SQL semantics.
    if first.1 == Value::Null {
        return Ok(Value::Null);
    }
    if first.0 != second.0 && second.0 < first.1 {
        return Ok(Value::Bool(true));
    }
    if second.1 == Value::Null {
        return Ok(Value::Null);
    }
    Ok(Value::Bool(first.0 == second.0))
}
