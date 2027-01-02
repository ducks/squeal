use super::{column_functions, enums, parser, types::*};

pub(super) fn information_schema(ty: Type) -> bool {
    matches!(
        ty,
        Type::Domain(_) | Type::Array(super::array::Element::Domain(_))
    )
}

pub(super) fn visible(oid: u32, context: EvaluationContext) -> Value {
    use super::vector_catalog::Kind::{Dense, Half};
    let registry = context.enums.unwrap_or_else(|| enums::empty_registry());
    if super::type_metadata::identity(oid).is_some() {
        return Value::Bool(true);
    }
    let builtin = || super::functions::input_functions().map(|(ty, _)| ty);
    let namespace = |name: &str| {
        context.path_text.and_then(|path| {
            path.split(',')
                .position(|s| s.trim().trim_matches('"') == name)
        })
    };
    let public = namespace("public").or_else(|| {
        (context.path_text.is_none() && context.search_path.public_visible(None)).then_some(0)
    });
    let info = namespace("information_schema");
    // Supported user paths always search pg_catalog implicitly first.
    if let Some(ty) = builtin().find(|ty| ty.oid() as u32 == oid) {
        if !information_schema(ty) {
            return Value::Bool(true);
        }
        let shadowed = matches!((public, info), (Some(p), Some(i)) if p < i)
            && (registry.resolve(None, ty.name()).is_some()
                || registry.multirange_named(ty.name()).is_some()
                || registry
                    .definitions
                    .values()
                    .any(|d| d.array_oid.is_some() && d.array_name() == ty.name()));
        return Value::Bool(info.is_some() && !shadowed);
    }
    let name = if let Some(d) = registry.definitions.get(&oid) {
        if let Some(schema) = &d.composite_schema {
            return Value::Bool(namespace(schema).is_some());
        }
        d.name.clone()
    } else if let Some(d) = registry
        .definitions
        .values()
        .find(|d| d.multirange_oid == Some(oid))
    {
        if let Some(schema) = d.array_schema() {
            return Value::Bool(namespace(schema).is_some());
        }
        d.companion_name()
    } else if let Some(d) = registry
        .definitions
        .values()
        .find(|d| d.array_oid == Some(oid))
    {
        if let Some(schema) = d.array_schema() {
            return Value::Bool(namespace(schema).is_some());
        }
        d.array_name()
    } else if let Some(d) = registry
        .definitions
        .values()
        .find(|d| d.range_array_oid == Some(oid))
    {
        d.range_array_name()
    } else if registry.hstore_oid() == Some(oid)
        || [Dense, Half]
            .into_iter()
            .any(|kind| registry.vector.type_oid(kind) == Some(oid))
    {
        return Value::Bool(public.is_some());
    } else {
        return Value::Null;
    };
    let info_first = matches!((public, info), (Some(p), Some(i)) if i < p);
    Value::Bool(
        public.is_some()
            && !builtin().any(|ty| (info_first || !information_schema(ty)) && ty.name() == name),
    )
}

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
    // Resolve catalog identities without advertising an executable column codec.
    let simple = match trimmed.split_once('.') {
        Some((schema, ty)) if schema.eq_ignore_ascii_case("pg_catalog") => ty,
        _ => trimmed,
    };
    // The polymorphic pseudo-type is a reserved word in the SQL grammar.
    if simple == "\"any\"" {
        return Ok(Type::Any.oid() as u32);
    }
    if let Some(ty) = super::type_metadata::supplemental().iter().find(|ty| {
        simple.eq_ignore_ascii_case(ty.name)
            || (ty.element != 0
                && simple
                    .strip_suffix("[]")
                    .is_some_and(|base| base.eq_ignore_ascii_case(ty.name.trim_start_matches('_'))))
    }) {
        return Ok(ty.oid);
    }
    let registry = context.enums.unwrap_or_else(|| enums::empty_registry());
    if context.search_path.public_visible(None) {
        let public = trimmed.strip_prefix("public.").unwrap_or(trimmed);
        for def in registry.definitions.values() {
            if let Some(array) = def.range_array_oid {
                if public == def.range_array_name() || public.strip_suffix("[]") == Some(&def.name)
                {
                    return Ok(array);
                }
            }
        }
    }
    let ty = parser::parse_type_name_with_path(name, registry, context.search_path)
        .map_err(|e| type_error(name, e))?;
    let scalar = match ty {
        Type::Array(e) => e.ty(),
        _ => ty,
    };
    let lookup = match scalar {
        Type::MultiRange(kind) => Some(kind.range().oid() as u32),
        Type::Composite(id) => Some(id),
        Type::Domain(d) => Some(d.oid() as u32),
        _ => None,
    };
    if let (Some(id), Some(role), Some(names)) = (lookup, context.role_oid, context.relations) {
        if let Some(schema) = registry
            .definitions
            .get(&id)
            .and_then(|def| def.array_schema())
        {
            if !names
                .type_schema_usage
                .get(schema)
                .is_some_and(|roles| roles.contains(&role))
            {
                return Err(SqlError::new(
                    "42501",
                    format!("permission denied for schema {schema}"),
                ));
            }
        }
    }
    Ok(ty.oid() as u32)
}

pub fn output(oid: u32, context: EvaluationContext) -> String {
    match oid {
        2278 => "void".into(),
        2281 => "internal".into(),
        1034 => Type::AclArray.display_name().into(),
        2249 => "record".into(),
        _ => match column_functions::format_type(oid, None, context) {
            Ok(name) if name != "???" => name,
            _ => oid.to_string(),
        },
    }
}

pub(crate) fn namespace_input(value: &str, context: EvaluationContext) -> Result<u32> {
    if value == "-" {
        return Ok(0);
    }
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        return super::oid::parse(value);
    }
    let parts = super::regproc::identifiers(value)?;
    let [name] = parts.as_slice() else {
        return Err(SqlError::new("42601", "invalid name syntax"));
    };
    match name.as_str() {
        "public" => Ok(2200),
        "pg_catalog" => Ok(11),
        name if context.temp_namespace != 0
            && name == format!("pg_temp_{}", context.temp_namespace) =>
        {
            Ok(context.temp_namespace)
        }
        _ => context
            .relations
            .and_then(|r| r.schema_oids.get(name).copied())
            .ok_or_else(|| SqlError::new("3F000", format!("schema \"{name}\" does not exist"))),
    }
}

pub(super) fn namespace_output(oid: u32, context: EvaluationContext) -> String {
    match oid {
        0 => "-".into(),
        11 => "pg_catalog".into(),
        2200 => "public".into(),
        id if id == context.temp_namespace => format!("pg_temp_{id}"),
        _ => context
            .relations
            .and_then(|r| r.schema_oids.iter().find(|(_, value)| **value == oid))
            .map_or_else(|| oid.to_string(), |(name, _)| super::regclass::quote(name)),
    }
}

pub(super) fn validate_cast(source: Type, target: Type) -> Result<()> {
    if !matches!(source, Type::Regtype | Type::Regnamespace)
        && !matches!(target, Type::Regtype | Type::Regnamespace)
    {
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
            | Type::Oid,
            Type::Regtype | Type::Regnamespace,
        )
        | (Type::Regtype, Type::Regtype)
        | (Type::Regnamespace, Type::Regnamespace)
        | (
            Type::Regtype | Type::Regnamespace,
            Type::Text | Type::Name | Type::Oid | Type::Int4 | Type::Int8,
        ) => Ok(()),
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
        (Value::Text(name), Type::Regnamespace) => {
            Ok(Value::Namespace(namespace_input(&name, context)?))
        }
        (Value::Text(name), Type::Regtype) => Ok(Value::TypeOid(input(&name, context)?)),
        (Value::Integer(n), Type::Regtype | Type::Regnamespace) => {
            let oid = if matches!(source, Type::Int2 | Type::Int4) {
                n as u32
            } else {
                u32::try_from(n).map_err(|_| SqlError::new("22003", "OID out of range"))?
            };
            Ok(if target == Type::Regnamespace {
                Value::Namespace(oid)
            } else {
                Value::TypeOid(oid)
            })
        }
        (Value::TypeOid(oid) | Value::Namespace(oid), Type::Oid | Type::Int8) => {
            Ok(Value::Integer(i64::from(oid)))
        }
        (Value::TypeOid(oid) | Value::Namespace(oid), Type::Int4) => {
            Ok(Value::Integer(i64::from(oid as i32)))
        }
        (Value::Namespace(oid), Type::Text | Type::Name) => cast_context(
            Value::Text(namespace_output(oid, context)),
            Type::Text,
            target,
            explicit,
            context,
        ),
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

fn type_error(name: &str, error: SqlError) -> SqlError {
    if error.code == "0A000" {
        if let Ok(parts) = super::regproc::identifiers(name) {
            let formatted = parts.join(".");
            if parts.len() > 3 {
                return SqlError::new(
                    "42601",
                    format!("improper qualified name (too many dotted names): {formatted}"),
                );
            }
            if parts.len() == 3 {
                return SqlError::new(
                    "0A000",
                    format!("cross-database references are not implemented: {formatted}"),
                );
            }
        }
    }
    // Type lookup can fail before the parser checks for trailing identifiers.
    if error.code == "42704" && !name.contains(['"', '.', '(', '[']) {
        let mut words = name.split_ascii_whitespace();
        if let (Some(first), Some(second)) = (words.next(), words.next()) {
            let start = name.find(first).unwrap() + first.len();
            let position = name[..start + name[start..].find(second).unwrap()]
                .chars()
                .count()
                + 1;
            let mut syntax =
                SqlError::new("42601", format!("syntax error at or near \"{second}\""))
                    .at(position);
            syntax.context = Some(format!("invalid type name \"{name}\"").into());
            return syntax;
        }
    }
    error
}
