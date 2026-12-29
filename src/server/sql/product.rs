use super::{float4::Float4, float8::Float8, types::*};

pub(super) fn result_type(left: Type, right: Type) -> Option<Type> {
    use Type::*;
    match (left.numeric_base(), right.numeric_base()) {
        (Numeric, Numeric | Int2 | Int4 | Int8 | Unknown)
        | (Int2 | Int4 | Int8 | Unknown, Numeric) => Some(Numeric),
        (Float4, Float4 | Unknown) | (Unknown, Float4) => Some(Float4),
        (Float4 | Float8, Int2 | Int4 | Int8 | Numeric | Float4 | Float8)
        | (Int2 | Int4 | Int8 | Numeric | Unknown, Float8)
        | (Int2 | Int4 | Int8 | Numeric, Float4)
        | (Float8, Unknown) => Some(Float8),
        _ => None,
    }
}

pub(super) fn evaluate(left: Value, right: Value) -> Result<Value> {
    match (left, right) {
        (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
        (Value::Numeric(a), Value::Numeric(b)) => Ok(Value::Numeric(a.multiply(&b)?)),
        (Value::Float4(a), Value::Float4(b)) => {
            let (x, y) = (a.get(), b.get());
            let result = x * y;
            check(f64::from(x), f64::from(y), f64::from(result))?;
            Ok(Value::Float4(Float4::new(result)))
        }
        (Value::Float8(a), Value::Float8(b)) => {
            let (x, y) = (a.get(), b.get());
            let result = x * y;
            check(x, y, result)?;
            Ok(Value::Float8(Float8::new(result)))
        }
        _ => Err(SqlError::new("XX000", "invalid multiplication operands")),
    }
}

pub(super) fn check(x: f64, y: f64, result: f64) -> Result<()> {
    if result.is_infinite() && x.is_finite() && y.is_finite() {
        return Err(SqlError::new("22003", "value out of range: overflow"));
    }
    if result == 0.0 && x != 0.0 && y != 0.0 {
        return Err(SqlError::new("22003", "value out of range: underflow"));
    }
    Ok(())
}

pub(super) fn float_arithmetic(op: &str, left: Value, right: Value) -> Result<Value> {
    macro_rules! apply {
        ($a:expr,$b:expr,$kind:ident) => {{
            let (x, y) = ($a.get(), $b.get());
            let z = match op {
                "+" => x + y,
                "-" => x - y,
                "/" if y == 0.0 && !x.is_nan() => {
                    return Err(SqlError::new("22012", "division by zero"));
                }
                "/" => x / y,
                _ => unreachable!(),
            };
            if z.is_infinite() && x.is_finite() && y.is_finite() {
                return Err(SqlError::new("22003", "value out of range: overflow"));
            }
            if op == "/" && z == 0.0 && x != 0.0 && y.is_finite() {
                return Err(SqlError::new("22003", "value out of range: underflow"));
            }
            Ok(Value::$kind($kind::new(z)))
        }};
    }
    match (left, right) {
        (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
        (Value::Float4(a), Value::Float4(b)) => apply!(a, b, Float4),
        (Value::Float8(a), Value::Float8(b)) => apply!(a, b, Float8),
        _ => Err(SqlError::new("XX000", "invalid floating point operands")),
    }
}
