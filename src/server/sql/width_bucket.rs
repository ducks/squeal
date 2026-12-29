use super::{
    bind::{self, Bound, Kind},
    numeric::{self, Numeric},
    types::*,
};

pub(super) fn bind_call(args: Vec<Bound>) -> Result<Bound> {
    let invalid = || SqlError::new("42883", "unsupported function signature: width_bucket");
    if args.len() != 4
        || !matches!(args[3].ty, Type::Int2 | Type::Int4 | Type::Unknown)
        || args[..3].iter().any(|a| {
            !matches!(
                a.ty.numeric_base(),
                Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Float4
                    | Type::Float8
                    | Type::Numeric
                    | Type::Unknown
            )
        })
    {
        return Err(invalid());
    }
    // With no exact numeric match, float8 is the preferred numeric type.
    let operands = &args[..3];
    let target = if operands.iter().any(|a| a.ty.is_numeric())
        && !operands
            .iter()
            .any(|a| matches!(a.ty, Type::Float4 | Type::Float8))
    {
        Type::Numeric
    } else {
        Type::Float8
    };
    let args = args
        .into_iter()
        .enumerate()
        .map(|(i, a)| bind::coerce(a, if i == 3 { Type::Int4 } else { target }))
        .collect::<Result<_>>()?;
    Ok(Bound {
        kind: Kind::WidthBucket(args),
        ty: Type::Int4,
        label: "width_bucket".into(),
    })
}

fn invalid(message: &'static str) -> SqlError {
    SqlError::new("2201G", message)
}

pub(super) fn evaluate(
    args: &[Bound],
    row: &[Value],
    params: &[Value],
    ctx: EvaluationContext,
) -> Result<Value> {
    let args = args
        .iter()
        .map(|a| bind::evaluate(a, row, params, ctx))
        .collect::<Result<Vec<_>>>()?;
    if args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let bad_type = || SqlError::new("XX000", "invalid width_bucket arguments");
    let [x, a, b, Value::Integer(n)] = args.as_slice() else {
        return Err(bad_type());
    };
    let count = i32::try_from(*n).map_err(|_| bad_type())?;
    if count <= 0 {
        return Err(invalid("count must be greater than zero"));
    }
    let nan = || invalid("operand, lower bound, and upper bound cannot be NaN");
    let bucket = match (x, a, b) {
        (Value::Numeric(x), Value::Numeric(a), Value::Numeric(b)) => {
            if x.is_nan() || a.is_nan() || b.is_nan() {
                return Err(nan());
            }
            if a.is_infinite() || b.is_infinite() {
                return Err(invalid("lower and upper bounds must be finite"));
            }
            bucket(x, a, b, count, decimal)?
        }
        (Value::Float8(x), Value::Float8(a), Value::Float8(b)) => {
            let (x, a, b) = (x.get(), a.get(), b.get());
            if x.is_nan() || a.is_nan() || b.is_nan() {
                return Err(nan());
            }
            if !a.is_finite() || !b.is_finite() {
                return Err(invalid("lower and upper bounds must be finite"));
            }
            bucket(x, a, b, count, |x, a, b, count| {
                // Halving keeps the span finite even across the extremes of float8.
                let fraction = if (b - a).is_infinite() {
                    (x / 2. - a / 2.) / (b / 2. - a / 2.)
                } else {
                    (x - a) / (b - a)
                };
                // Rounding to 1.0 must not put an interior value past the last bucket.
                Ok(((fraction * f64::from(count)) as i32).min(count - 1) + 1)
            })?
        }
        _ => return Err(bad_type()),
    };
    Ok(Value::Integer(i64::from(bucket)))
}

fn bucket<T: PartialOrd>(
    x: T,
    a: T,
    b: T,
    count: i32,
    interior: impl FnOnce(T, T, T, i32) -> Result<i32>,
) -> Result<i32> {
    if a == b {
        Err(invalid("lower bound cannot equal upper bound"))
    } else if (a < b && x < a) || (a > b && x > a) {
        Ok(0)
    } else if (a < b && x >= b) || (a > b && x <= b) {
        count
            .checked_add(1)
            .ok_or_else(|| SqlError::new("22003", "integer out of range"))
    } else {
        interior(x, a, b, count)
    }
}

fn decimal(x: &Numeric, a: &Numeric, b: &Numeric, count: i32) -> Result<i32> {
    // Find the first boundary strictly beyond x by cross multiplication.
    // This avoids decimal division and takes at most 31 exact comparisons.
    let distance = x.clone().combine(a.clone(), true)?.abs();
    let span = b.clone().combine(a.clone(), true)?.abs();
    let scaled = distance.multiply(&numeric::input(&count.to_string())?)?;
    let (mut low, mut high) = (1, count);
    while low < high {
        let mid = low + (high - low) / 2;
        if span.multiply(&numeric::input(&mid.to_string())?)? <= scaled {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    Ok(low)
}
