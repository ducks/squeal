use super::types::*;

pub fn validate(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if source != Type::Jsonb && target != Type::Jsonb {
        return Ok(());
    }
    if matches!(
        (source, target),
        (
            Type::Jsonb,
            Type::Jsonb | Type::Json | Type::Text | Type::Name
        ) | (
            Type::Unknown | Type::Text | Type::Name | Type::Json,
            Type::Jsonb
        )
    ) {
        return Ok(());
    }
    if source == Type::Jsonb
        && matches!(
            target,
            Type::Bool | Type::Int2 | Type::Int4 | Type::Int8 | Type::Float8
        )
    {
        return Err(SqlError::new(
            "0A000",
            "jsonb scalar casts are not supported",
        ));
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
    validate(source, target)?;
    if value == Value::Null {
        return Ok(value);
    }
    match (value, target) {
        (Value::Jsonb(value), Type::Jsonb) => Ok(Value::Jsonb(value)),
        (Value::Text(text) | Value::Json(text), Type::Jsonb) => {
            Ok(Value::Jsonb(Box::new(super::jsonb::input(&text)?)))
        }
        (Value::Jsonb(value), Type::Json) => Ok(Value::Json(super::jsonb::output(&value))),
        (Value::Jsonb(value), _) => cast_context(
            Value::Text(super::jsonb::output(&value)),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("XX000", "invalid jsonb conversion")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Catalog, run};
    use super::*;

    #[test]
    fn unsupported_scalar_casts_and_capacity_errors_are_not_null_successes() {
        for target in [Type::Bool, Type::Int2, Type::Int4, Type::Int8, Type::Float8] {
            assert_eq!(
                cast(
                    Value::Null,
                    Type::Jsonb,
                    target,
                    true,
                    EvaluationContext::default()
                )
                .unwrap_err()
                .code,
                "0A000"
            );
        }
        let deep = format!("{}0{}", "[".repeat(129), "]".repeat(129));
        let mut catalog = Catalog::default();
        let query = format!("SELECT pg_input_is_valid('{deep}', 'jsonb')");
        assert_eq!(run(&query, &mut catalog).err().unwrap().code, "54001");
        let large = format!("[{}]", vec!["1e131071"; 260].join(","));
        let query = format!("SELECT pg_input_is_valid('{large}', 'jsonb')");
        assert_eq!(run(&query, &mut catalog).err().unwrap().code, "0A000");
    }
}
