use super::{column_functions, enums, parser, types::*};

pub fn input(name: &str, context: EvaluationContext) -> Result<u32> {
    if name == "-" {
        return Ok(0);
    }
    if !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()) {
        return super::oid::parse(name);
    }
    if name.len() > 4096 {
        return Err(SqlError::new("54000", "type name input limit exceeded"));
    }
    let trimmed = name.trim_ascii();
    if trimmed.is_empty() {
        return Err(SqlError::new(
            "42601",
            format!("invalid type name \"{name}\""),
        ));
    }
    let token = trimmed.split_ascii_whitespace().next().unwrap();
    if token.starts_with(['+', '-']) || token.bytes().all(|b| b.is_ascii_digit()) {
        let bad = if token.starts_with(['+', '-']) {
            &token[..1]
        } else {
            token
        };
        return Err(SqlError::new(
            "42601",
            format!("syntax error at or near \"{bad}\""),
        ));
    }
    // These catalog types are intentionally unavailable as ordinary column types.
    for (ty, oid) in [
        ("unknown", 705),
        ("void", 2278),
        ("record", 2249),
        ("pg_node_tree", 194),
    ] {
        if trimmed.eq_ignore_ascii_case(ty)
            || trimmed.eq_ignore_ascii_case(&format!("pg_catalog.{ty}"))
        {
            return Ok(oid);
        }
    }
    let registry = context.enums.unwrap_or_else(|| enums::empty_registry());
    let ty = parser::parse_type_name_with_path(name, registry, context.search_path)?;
    Ok(ty.oid() as u32)
}

pub fn output(oid: u32, context: EvaluationContext) -> String {
    match oid {
        2278 => "void".into(),
        2249 => "record".into(),
        _ => match column_functions::format_type(oid, None, context) {
            Ok(name) if name != "???" => name,
            _ => oid.to_string(),
        },
    }
}

pub(super) fn validate_cast(source: Type, target: Type) -> Result<()> {
    if source != Type::Regtype && target != Type::Regtype {
        return Ok(());
    }
    match (source.string_cast_type(), target.string_cast_type()) {
        (
            Type::Unknown
            | Type::Text
            | Type::Name
            | Type::Int2
            | Type::Int4
            | Type::Int8
            | Type::Oid
            | Type::Regtype,
            Type::Regtype,
        )
        | (Type::Regtype, Type::Text | Type::Name | Type::Oid | Type::Int4 | Type::Int8) => Ok(()),
        _ => Err(SqlError::new(
            "42846",
            format!(
                "cannot cast type {} to {}",
                source.display_name(),
                target.display_name()
            ),
        )),
    }
}

pub(super) fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    validate_cast(source, target)?;
    match (value, target.string_cast_type()) {
        (Value::Null, _) => Ok(Value::Null),
        (v, _) if source == target => Ok(v),
        (Value::Text(name), Type::Regtype) => Ok(Value::TypeOid(input(&name, context)?)),
        (Value::Integer(n), Type::Regtype) => Ok(Value::TypeOid(
            if matches!(source, Type::Int2 | Type::Int4) {
                n as u32
            } else {
                u32::try_from(n).map_err(|_| SqlError::new("22003", "OID out of range"))?
            },
        )),
        (Value::TypeOid(oid), Type::Oid | Type::Int8) => Ok(Value::Integer(i64::from(oid))),
        (Value::TypeOid(oid), Type::Int4) => Ok(Value::Integer(i64::from(oid as i32))),
        (Value::TypeOid(oid), Type::Text | Type::Name) => cast_context(
            Value::Text(output(oid, context)),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("XX000", "invalid regtype conversion")),
    }
}
