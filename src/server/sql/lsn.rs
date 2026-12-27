use super::types::*;

fn input(text: &str) -> Result<u64> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type pg_lsn: \"{text}\""),
        )
    };
    let half = |part: &str| {
        if !(1..=8).contains(&part.len()) || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        u64::from_str_radix(part, 16).map_err(|_| invalid())
    };
    let (hi, lo) = text.split_once('/').ok_or_else(invalid)?;
    Ok(half(hi)? << 32 | half(lo)?)
}

pub(super) fn output(value: u64) -> String {
    format!("{:X}/{:X}", value >> 32, value as u32)
}

pub(super) fn binary(op: &str, left: Value, right: Value) -> Result<Value> {
    match (op, left, right) {
        (_, Value::Null, _) | (_, _, Value::Null) => Ok(Value::Null),
        ("-", Value::PgLsn(a), Value::PgLsn(b)) => {
            let delta = i128::from(a) - i128::from(b);
            Ok(Value::Numeric(super::numeric::input(&delta.to_string())?))
        }
        ("+" | "-", Value::PgLsn(lsn), Value::Numeric(n))
        | ("+", Value::Numeric(n), Value::PgLsn(lsn)) => {
            n.adjust_lsn(lsn, op == "-").map(Value::PgLsn)
        }
        _ => Err(SqlError::new("XX000", "invalid pg_lsn operands")),
    }
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if source != Type::PgLsn && target != Type::PgLsn {
        return Ok(());
    }
    if matches!(
        (source, target),
        (Type::PgLsn, Type::PgLsn | Type::Text | Type::Name)
            | (Type::Unknown | Type::Text | Type::Name, Type::PgLsn)
    ) {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!(
            "cannot cast type {} to {}",
            source.display_name(),
            target.display_name()
        ),
    ))
}

pub fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    validate_cast(source, target)?;
    match (value, target) {
        (Value::Null, _) => Ok(Value::Null),
        (Value::PgLsn(v), Type::PgLsn) => Ok(Value::PgLsn(v)),
        (Value::Text(v), Type::PgLsn) => Ok(Value::PgLsn(input(&v)?)),
        (Value::PgLsn(v), _) => cast_context(
            Value::Text(output(v)),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("XX000", "invalid pg_lsn conversion")),
    }
}
