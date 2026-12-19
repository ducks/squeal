use super::types::*;

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if !matches!(source, Type::Hstore(_)) && !matches!(target, Type::Hstore(_)) {
        return Ok(());
    }
    if source == target
        || matches!(
            (source, target),
            (Type::Unknown | Type::Text | Type::Name, Type::Hstore(_))
                | (Type::Hstore(_), Type::Text | Type::Name)
        )
    {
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
    if let Value::Hstore(oid, _) = &value {
        if source != Type::Hstore(*oid) {
            return Err(SqlError::new("42846", "invalid hstore source identity"));
        }
    }
    for ty in [source, target] {
        if let Type::Hstore(oid) = ty {
            if context.enums.and_then(|registry| registry.hstore_oid()) != Some(oid) {
                return Err(SqlError::new(
                    "42704",
                    format!("hstore type with OID {oid} does not exist"),
                ));
            }
        }
    }
    match (value, target) {
        (Value::Null, _) => Ok(Value::Null),
        (Value::Text(text), Type::Hstore(oid)) => {
            Ok(Value::Hstore(oid, super::hstore::input(&text)?))
        }
        (Value::Hstore(oid, value), Type::Hstore(target)) if oid == target => {
            Ok(Value::Hstore(oid, value))
        }
        (Value::Hstore(_, value), _) => cast_context(
            Value::Text(value.output()),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("42846", "invalid hstore cast value")),
    }
}
