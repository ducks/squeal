use super::types::*;

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if !matches!(source, Type::Halfvec(_)) && !matches!(target, Type::Halfvec(_)) {
        return Ok(());
    }
    if matches!((source,target),(Type::Halfvec(a),Type::Halfvec(b)) if a.oid != b.oid) {
        return Err(SqlError::new(
            "42846",
            "cannot cast between distinct halfvec type identities",
        ));
    }
    if matches!(
        (source, target),
        (Type::Halfvec(_), Type::Halfvec(_) | Type::Text | Type::Name)
            | (Type::Unknown | Type::Text | Type::Name, Type::Halfvec(_))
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
    let registry = context
        .enums
        .unwrap_or_else(|| super::enums::empty_registry());
    if matches!(source, Type::Halfvec(identity) if !identity.registered(registry))
        || matches!(target, Type::Halfvec(identity) if !identity.registered(registry))
    {
        return Err(SqlError::new(
            "42704",
            "halfvec type identity no longer exists",
        ));
    }
    match (value, target) {
        (Value::Null, _) => Ok(Value::Null),
        (Value::Halfvec(v), Type::Halfvec(dim)) => {
            v.check_dimensions(dim.dimensions)?;
            Ok(Value::Halfvec(v))
        }
        (Value::Text(text), Type::Halfvec(dim)) => {
            let v = super::halfvec::input(&text)?;
            v.check_dimensions(dim.dimensions)?;
            Ok(Value::Halfvec(v))
        }
        (Value::Halfvec(v), _) => cast_context(
            Value::Text(v.output()),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("42846", "invalid halfvec cast value")),
    }
}
