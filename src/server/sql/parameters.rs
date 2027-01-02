use super::parser::{Expr, ExprKind, Item, Select, Source};
use super::types::*;

pub const MAX_PARAMETERS: usize = 128;
const MAX_BYTES: usize = 32 * 1024 * 1024;

pub fn resolve(select: &mut Select, types: &[Type]) -> Result<()> {
    validate_declarations(types)?;
    resolve_select(select, types)
}

fn validate_declarations(types: &[Type]) -> Result<()> {
    if types.len() > MAX_PARAMETERS {
        return Err(SqlError::new("54000", "parameter count limit exceeded"));
    }
    if types.contains(&Type::Unknown) {
        return Err(SqlError::new(
            "0A000",
            "parameter type inference is not supported",
        ));
    }
    Ok(())
}

pub fn resolve_rows(rows: &mut [Vec<Expr>], types: &[Type]) -> Result<()> {
    validate_declarations(types)?;
    for expr in rows.iter_mut().flatten() {
        resolve_expr(expr, types, 0)?;
    }
    Ok(())
}

fn resolve_select(select: &mut Select, types: &[Type]) -> Result<()> {
    for item in &mut select.items {
        if let Item::Subscripts(query, ..) = item {
            resolve_select(query, types)?;
        } else if let Item::Expr(expr, _) = item {
            resolve_expr(expr, types, 0)?;
        }
    }
    for source in &mut select.sources {
        resolve_source(source, types, 0)?;
    }
    if let Some(expr) = &mut select.filter {
        resolve_expr(expr, types, 0)?;
    }
    for expr in select.group_by.iter_mut().chain(&mut select.having) {
        resolve_expr(expr, types, 0)?;
    }
    for query in &mut select.memberships {
        resolve_select(query, types)?;
    }
    for (_, arm) in &mut select.unions {
        resolve_select(arm, types)?;
    }
    for expr in select
        .order
        .iter_mut()
        .map(|(e, _)| e)
        .chain(select.distinct_on.iter_mut())
    {
        resolve_expr(expr, types, 0)?;
    }
    if let Some(expr) = &mut select.offset {
        resolve_expr(expr, types, 0)?;
    }
    if let Some(expr) = &mut select.limit {
        resolve_expr(expr, types, 0)?;
    }
    Ok(())
}

fn resolve_source(source: &mut Source, types: &[Type], depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(SqlError::new("54000", "join nesting limit exceeded"));
    }
    match source {
        Source::Table(..) | Source::Only(..) | Source::Working(_) => {}
        Source::Derived(query, ..) | Source::Recursive(query, ..) => resolve_select(query, types)?,
        Source::Sample(_, _, _, args)
        | Source::TableFunction(_, args, ..)
        | Source::PartitionOrdinal(_, args, ..)
        | Source::Function(_, args)
        | Source::Series(_, args)
        | Source::Subscripts(_, args) => {
            for expr in args {
                resolve_expr(expr, types, 0)?;
            }
        }
        Source::Using(left, right, ..) => {
            resolve_source(left, types, depth + 1)?;
            resolve_source(right, types, depth + 1)?;
        }
        Source::Join(left, right, on, _) => {
            resolve_source(left, types, depth + 1)?;
            resolve_source(right, types, depth + 1)?;
            resolve_expr(on, types, 0)?;
        }
    }
    Ok(())
}

pub(super) fn resolve_expr(expr: &mut Expr, types: &[Type], depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(SqlError::new("54000", "expression nesting limit exceeded"));
    }
    match &mut expr.kind {
        ExprKind::Parameter(index, ty) => {
            // Leave missing declarations to normal binding order and diagnostics.
            *ty = index.checked_sub(1).and_then(|n| types.get(n)).copied();
        }
        ExprKind::ScalarSelect(_)
        | ExprKind::Default
        | ExprKind::CurrentTimestamp(_)
        | ExprKind::Literal(..)
        | ExprKind::Attribute(..)
        | ExprKind::ExpandedField(..)
        | ExprKind::WholeRow(_)
        | ExprKind::Column(..) => {}
        ExprKind::InferredParameter(..) => {
            return Err(SqlError::new(
                "XX000",
                "inferred parameter in fixed declaration path",
            ));
        }
        ExprKind::Cast(inner, ..)
        | ExprKind::ExtractEpoch(inner)
        | ExprKind::Field(inner, _)
        | ExprKind::ReverseNullOrder(inner)
        | ExprKind::BitNot(inner)
        | ExprKind::UnaryPlus(inner)
        | ExprKind::UnaryMinus(inner)
        | ExprKind::Not(inner)
        | ExprKind::Is(inner, ..) => resolve_expr(inner, types, depth + 1)?,
        ExprKind::Binary(_, left, right) | ExprKind::ScalarArray(_, left, right, _) => {
            resolve_expr(left, types, depth + 1)?;
            resolve_expr(right, types, depth + 1)?;
        }
        ExprKind::ArrayProbe(left, _) | ExprKind::InSelect(left, ..) => {
            resolve_expr(left, types, depth + 1)?
        }
        ExprKind::In(left, args, _) => {
            resolve_expr(left, types, depth + 1)?;
            for arg in args {
                resolve_expr(arg, types, depth + 1)?;
            }
        }
        ExprKind::Array(args, _)
        | ExprKind::ArrayRows(_, args)
        | ExprKind::Call(_, args)
        | ExprKind::RoutineCall(_, args)
        | ExprKind::Exists(_, args)
        | ExprKind::Row(args)
        | ExprKind::AtZone(args)
        | ExprKind::Coalesce(args)
        | ExprKind::NullIf(args)
        | ExprKind::MinMax(_, args) => {
            for arg in args {
                resolve_expr(arg, types, depth + 1)?;
            }
        }
        ExprKind::Case(branches, fallback, test) => {
            if let Some(test) = test {
                resolve_expr(test, types, depth + 1)?;
            }
            for (condition, result) in branches {
                resolve_expr(condition, types, depth + 1)?;
                resolve_expr(result, types, depth + 1)?;
            }
            resolve_expr(fallback, types, depth + 1)?;
        }
    }
    Ok(())
}

pub fn validate(types: &[Type], values: &[Value]) -> Result<()> {
    if types.len() != values.len() {
        return Err(SqlError::new(
            "08P01",
            format!(
                "supplied {} parameters, but prepared query requires {}",
                values.len(),
                types.len()
            ),
        ));
    }
    let mut bytes = 0usize;
    for (index, (ty, value)) in types.iter().zip(values).enumerate() {
        if matches!(ty, Type::Halfvec(identity) if !identity.valid()) {
            return Err(SqlError::new(
                "42704",
                "halfvec type identity no longer exists",
            ));
        }
        if matches!(ty, Type::Timestamp(Some(precision)) | Type::Timestamptz(Some(precision)) if *precision > 6)
        {
            return Err(SqlError::new(
                "22023",
                "invalid timestamp parameter precision",
            ));
        }
        match (ty, value) {
            (Type::Domain(_), v) if super::engine::stored_value_valid(v, *ty) => {}
            (Type::Array(element), Value::Array(value)) => {
                if !super::array::valid(value, *element) {
                    return Err(SqlError::new("22P03", "invalid array parameter"));
                }
            }
            (Type::Inet, Value::Inet(value)) => {
                if !value.valid() {
                    return Err(SqlError::new("22P03", "invalid inet parameter"));
                }
            }
            (Type::Jsonb, Value::Jsonb(value)) => {
                if !super::jsonb::valid(value) {
                    return Err(SqlError::new("22P03", "invalid jsonb parameter"));
                }
            }
            (Type::Json, Value::Json(text)) => {
                if text.len() > 1024 * 1024 {
                    return Err(SqlError::new(
                        "54000",
                        "individual parameter payload limit exceeded",
                    ));
                }
                super::json::validate(text)?;
            }
            (Type::Date, Value::Date(value)) => {
                if !super::date::valid(*value) {
                    return Err(SqlError::new("22008", "date out of range"));
                }
            }
            (&super::tid::TYPE, Value::Tid(..)) => {}
            (Type::Scalar(t), v @ Value::Scalar(k, s))
                if k == t && k.parse(s, -1).as_ref() == Ok(v) => {}
            (ty, Value::Bits(s)) if super::bits::valid(s, *ty) => {}
            (Type::Bytea, Value::Bytes(data)) => {
                if data.len() > 1024 * 1024 {
                    return Err(SqlError::new(
                        "54000",
                        "individual parameter payload limit exceeded",
                    ));
                }
            }
            (_, Value::Null)
            | (Type::Bool, Value::Bool(_))
            | (Type::Int8, Value::Integer(_))
            | (Type::Numeric | Type::NumericModified { .. }, Value::Numeric(_))
            | (Type::TsVector, Value::TsVector(_))
            | (Type::TsQuery, Value::TsQuery(_))
            | (Type::TxidSnapshot, Value::Text(_))
            | (Type::PgLsn, Value::PgLsn(_))
            | (Type::Uuid, Value::Uuid(_))
            | (Type::Int4Range | Type::AnyRange, Value::Int4Range(_))
            | (Type::Int4MultiRange, Value::Int4MultiRange(_))
            | (Type::Float4, Value::Float4(_))
            | (Type::Float8, Value::Float8(_))
            | (Type::Regproc, Value::Procedure(_))
            | (Type::Regclass, Value::Relation(_))
            | (Type::Regnamespace, Value::Namespace(_))
            | (Type::Regtype, Value::TypeOid(_))
            | (Type::Char, Value::Byte(_)) => {}
            (Type::Registered(k), Value::Registered(other, _)) if k == other => {}
            (Type::Range(kind), Value::Range(v)) if v.kind == *kind => {}
            (Type::MultiRange(kind), Value::MultiRange(parts))
                if parts
                    .iter()
                    .all(|part| matches!(part,Value::Range(v) if v.kind==kind.range())) => {}
            (Type::AnyRange, Value::Range(_)) => {}
            (Type::Hstore(oid), Value::Hstore(id, value)) if oid == id && value.valid() => {}
            (Type::Halfvec(dim), Value::Halfvec(value)) => {
                value.check_dimensions(dim.dimensions)?;
            }
            (Type::Vector(dim), Value::Vector(value)) => {
                if !dim.valid() || !value.valid() {
                    return Err(SqlError::new("22P03", "invalid vector parameter"));
                }
                value.check_dimensions(dim.dimensions)?;
            }
            (Type::Enum(oid), Value::Enum(value))
                if *oid == value.oid && value.label.len() < 64 && !value.label.contains('\0') => {}
            (Type::AnyEnum, Value::Enum(value))
                if value.label.len() < 64 && !value.label.contains('\0') => {}
            (Type::Int4, Value::Integer(n)) => {
                if i32::try_from(*n).is_err() {
                    return Err(SqlError::new("22003", "integer out of range"));
                }
            }
            (Type::Int2, Value::Integer(n)) => {
                if i16::try_from(*n).is_err() {
                    return Err(SqlError::new("22003", "smallint out of range"));
                }
            }
            (Type::Oid, Value::Integer(n)) => {
                if u32::try_from(*n).is_err() {
                    return Err(SqlError::new("22003", "OID out of range"));
                }
            }
            (Type::Timestamp(precision), Value::Timestamp(value)) => {
                if !super::timestamp::valid(*value)
                    || super::timestamp::round(*value, *precision)? != *value
                {
                    return Err(SqlError::new("22008", "invalid timestamp parameter"));
                }
            }
            (Type::Timetz(p), Value::Timetz(v)) if v.valid(*p) => {}
            (Type::Timestamptz(precision), Value::Timestamptz(value)) => {
                super::timestamptz::validate_input(*value)?;
                if super::timestamptz::round(*value, *precision)? != *value {
                    return Err(SqlError::new("22008", "invalid timestamptz parameter"));
                }
            }
            (Type::Text | Type::Varchar(_) | Type::Name | Type::Cstring, Value::Text(text)) => {
                if let Type::Varchar(length) = ty {
                    if !super::varchar::valid(text, *length) {
                        return Err(SqlError::new("22001", "invalid varchar parameter"));
                    }
                }
                if *ty == Type::Name && text.len() >= 64 {
                    return Err(SqlError::new("42622", "identifier too long"));
                }
                if text.len() > 1024 * 1024 {
                    return Err(SqlError::new(
                        "54000",
                        "individual parameter payload limit exceeded",
                    ));
                }
                if text.contains('\0') {
                    return Err(SqlError::new(
                        "22021",
                        "text parameter contains a zero byte",
                    ));
                }
            }
            _ => {
                return Err(SqlError::new(
                    "42804",
                    format!(
                        "parameter ${} does not match declared type {}",
                        index + 1,
                        ty.display_name()
                    ),
                ));
            }
        }
        bytes = bytes
            .checked_add(value.bytes())
            .ok_or_else(|| SqlError::new("54000", "parameter payload limit exceeded"))?;
        if bytes > MAX_BYTES {
            return Err(SqlError::new("54000", "parameter payload limit exceeded"));
        }
    }
    Ok(())
}
