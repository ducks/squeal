use super::bind::{Bound, Kind, coerce};
use super::functions::Function;
use super::types::*;

pub(super) fn validate_cast(source: Type, target: Type) -> Result<()> {
    if (source == Type::PgNodeTree || target == Type::PgNodeTree)
        && source != target
        && !matches!(
            (source, target),
            (Type::Unknown, Type::PgNodeTree) | (Type::PgNodeTree, Type::Text)
        )
    {
        return Err(SqlError::new(
            "42846",
            format!(
                "cannot cast type {} to {}",
                source.display_name(),
                target.display_name()
            ),
        ));
    }
    Ok(())
}

pub(super) fn bind(
    function: Function,
    a: Bound,
    b: Bound,
    pretty: Option<Bound>,
    name: &str,
    position: usize,
) -> Result<Bound> {
    let (first, second) = if function == Function::PgGetExpr {
        (Type::PgNodeTree, Type::Oid)
    } else if matches!(
        function,
        Function::PgGetTriggerdef | Function::PgGetConstraintdef | Function::PgGetRuledef
    ) {
        (Type::Oid, Type::Bool)
    } else if matches!(
        function,
        Function::ShobjDescription | Function::ObjDescription
    ) {
        (Type::Oid, Type::Name)
    } else {
        (Type::Oid, Type::Int4)
    };
    let accepts = |source: Type, target: Type| {
        let source = source.domain_base();
        source == Type::Unknown
            || source == target
            || matches!(
                (source, target),
                (
                    Type::Int2
                        | Type::Int4
                        | Type::Int8
                        | Type::Regclass
                        | Type::Registered(super::reg_alias::Alias::Role)
                        | Type::Regproc
                        | Type::Regtype,
                    Type::Oid
                ) | (Type::Int2, Type::Int4)
            )
    };
    if !accepts(a.ty, first) || !accepts(b.ty, second) {
        return Err(SqlError::new(
            "42883",
            format!(
                "function {name}({}, {}) does not exist",
                a.ty.display_name(),
                b.ty.display_name()
            ),
        )
        .at(position));
    }
    let mut args = vec![coerce(a, first)?, coerce(b, second)?];
    if let Some(flag) = pretty {
        if !matches!(flag.ty, Type::Bool | Type::Unknown) {
            return Err(
                SqlError::new("42883", "pg_get_expr requires a boolean pretty flag").at(position),
            );
        }
        args.push(coerce(flag, Type::Bool)?);
    }
    Ok(Bound {
        kind: Kind::ColumnFunction(function, args),
        ty: Type::Text,
        label: name.into(),
    })
}

pub(super) fn evaluate(
    function: Function,
    a: Value,
    b: Value,
    pretty: Option<Value>,
    context: EvaluationContext,
) -> Result<Value> {
    if function == Function::CurrTid {
        return match (a, b) {
            (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
            (Value::Text(name), Value::Tid(b, o)) => context
                .resolver
                .ok_or_else(|| SqlError::new("0A000", "currtid2 requires a SELECT snapshot"))?
                .get(&name, (b, o), context.search_path),
            _ => Err(SqlError::new("XX000", "invalid currtid2 arguments")),
        };
    }
    let pretty = match pretty {
        None => false,
        Some(Value::Bool(flag)) => flag,
        Some(Value::Null) => return Ok(Value::Null),
        _ => return Err(SqlError::new("XX000", "invalid pg_get_expr flag")),
    };
    let a = match a {
        Value::GeneratedExpression(pair) => Value::Text(if pretty { pair.1 } else { pair.0 }),
        other => other,
    };
    Ok(match (function, a, b) {
        (Function::FormatType, Value::Integer(oid), modifier) => {
            let modifier = match modifier {
                Value::Null => None,
                Value::Integer(n) => Some(n as i32),
                _ => return Err(SqlError::new("XX000", "invalid type modifier")),
            };
            Value::Text(format_type(oid as u32, modifier, context)?)
        }
        (_, Value::Null, _) | (_, _, Value::Null) => Value::Null,
        (Function::PgGetRuledef, Value::Integer(oid), Value::Bool(pretty)) => {
            return super::engine::rules::definition(oid as u32, pretty, context);
        }
        (Function::PgGetTriggerdef, Value::Integer(oid), Value::Bool(pretty)) => {
            return super::engine::triggers::definition(oid as u32, pretty, context);
        }
        (Function::PgGetConstraintdef, Value::Integer(oid), Value::Bool(pretty)) => {
            let Some(key) = context
                .relations
                .and_then(|r| r.indexes.constraints.get(&(oid as u32)))
            else {
                return Ok(Value::Null);
            };
            let def = key.as_ref().map_err(Clone::clone)?;
            Value::Text(
                if pretty {
                    def.pretty.as_ref().unwrap_or(&def.sql)
                } else {
                    &def.sql
                }
                .clone(),
            )
        }
        (Function::ShobjDescription, Value::Integer(oid), Value::Text(class)) => {
            if class == "pg_authid" {
                context
                    .relations
                    .and_then(|r| r.role_comments.get(&(oid as u32)))
                    .cloned()
                    .map_or(Value::Null, Value::Text)
            } else {
                Value::Null
            }
        }
        (Function::ObjDescription, Value::Integer(oid), Value::Text(class)) => {
            if class == "pg_largeobject" {
                context
                    .resolver
                    .and_then(|r| r.object_description(oid as u32))
                    .map_or(Value::Null, Value::Text)
            } else if class == "pg_proc" {
                context
                    .routines
                    .and_then(|r| r.aggregates.get(&(oid as u32)))
                    .and_then(|a| a.comment.clone())
                    .map_or(Value::Null, Value::Text)
            } else if class == "pg_class" {
                context
                    .relations
                    .and_then(|r| r.comments.get(&(oid as u32)))
                    .and_then(|c| c.get(&0))
                    .cloned()
                    .map_or(Value::Null, Value::Text)
            } else {
                Value::Null
            }
        }
        (Function::ColDescription, Value::Integer(oid), Value::Integer(column)) => context
            .relations
            .and_then(|r| r.comments.get(&(oid as u32)))
            .and_then(|comments| comments.get(&(column as u32)))
            .cloned()
            .map_or(Value::Null, Value::Text),
        (Function::PgGetExpr, Value::Text(expression), Value::Integer(oid)) => {
            // pg_attrdef already deparsed the native default in its catalog snapshot.
            let oid = oid as u32;
            if oid == 0
                || super::regclass::catalog_name(oid).is_some()
                || context
                    .relations
                    .is_some_and(|r| r.names.values().any(|id| *id == oid))
            {
                Value::Text(expression)
            } else {
                Value::Null
            }
        }
        _ => return Err(SqlError::new("XX000", "invalid catalog function arguments")),
    })
}

pub(super) fn catalog_definition(
    f: Function,
    mut args: Vec<Bound>,
    position: usize,
) -> Result<Bound> {
    if f == Function::PgGetRuledef {
        let [oid, pretty]: [Bound; 2] = args.try_into().map_err(|_| {
            SqlError::new("42883", "expected pg_get_ruledef(oid, boolean)").at(position)
        })?;
        return bind(f, oid, pretty, None, "pg_get_ruledef", position);
    }
    if matches!(f, Function::PgGetConstraintdef | Function::PgGetTriggerdef) {
        let label = if f == Function::PgGetTriggerdef {
            "pg_get_triggerdef"
        } else {
            "pg_get_constraintdef"
        };
        let pretty = match args.len() {
            2 => args.pop().unwrap(),
            1 => Bound {
                kind: Kind::Literal(Value::Bool(false)),
                ty: Type::Bool,
                label: String::new(),
            },
            _ => {
                return Err(
                    SqlError::new("42883", format!("expected {label}(oid [, boolean])"))
                        .at(position),
                );
            }
        };
        return bind(f, args.pop().unwrap(), pretty, None, label, position);
    }
    let invalid = || {
        SqlError::new(
            "42883",
            "expected pg_get_indexdef(oid) or pg_get_indexdef(oid, integer, boolean)",
        )
        .at(position)
    };
    if !matches!(args.len(), 1 | 3) {
        return Err(invalid());
    }
    for (arg, target) in args.iter_mut().zip([Type::Oid, Type::Int4, Type::Bool]) {
        if arg.ty != target
            && arg.ty != Type::Unknown
            && !matches!(
                (arg.ty, target),
                (
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Regclass,
                    Type::Oid
                ) | (Type::Int2, Type::Int4)
            )
        {
            return Err(invalid());
        }
        *arg = coerce(arg.clone(), target)?;
    }
    Ok(Bound {
        kind: Kind::IndexDefinition(args),
        label: "pg_get_indexdef".into(),
        ty: Type::Text,
    })
}

pub(super) fn definition(args: &[Value], context: EvaluationContext) -> Result<Value> {
    if args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let (oid, column, pretty) = match args {
        [Value::Integer(oid)] => (*oid, 0, false),
        [Value::Integer(oid), Value::Integer(n), Value::Bool(pretty)] => (*oid, *n, *pretty),
        _ => return Err(SqlError::new("XX000", "invalid index definition arguments")),
    };
    let Some(definition) = context.relations.and_then(|r| r.indexes.get(oid as u32)) else {
        return Ok(Value::Null);
    };
    if column == 0 {
        let mut sql = definition.sql.clone();
        if pretty {
            let offset = definition.public_offset.ok_or_else(|| {
                SqlError::new(
                    "0A000",
                    "pretty printing this index definition is unsupported",
                )
            })?;
            if let Some((len, suffix)) = &definition.pretty_suffix {
                sql.replace_range(sql.len() - len.., suffix);
            }
            if context.search_path.public_visible(None) {
                sql.replace_range(offset..offset + "public.".len(), "");
            }
        }
        return Ok(Value::Text(sql));
    }
    Ok(Value::Text(
        definition
            .columns
            .get((column - 1) as usize)
            .map(|key| {
                if pretty {
                    key.pretty.as_ref().unwrap_or(&key.sql).clone()
                } else {
                    key.sql.clone()
                }
            })
            .unwrap_or_default(),
    ))
}

pub(super) fn format_type(
    oid: u32,
    modifier: Option<i32>,
    context: EvaluationContext,
) -> Result<String> {
    use super::vector_catalog::Kind::{Dense, Half};
    match oid {
        0 => return Ok("-".into()),
        705 => return Ok("unknown".into()),
        _ => {}
    }
    if let Some(ty) = super::type_metadata::identity(oid) {
        return if ty.element == 0 {
            Ok(ty.name.into())
        } else {
            Ok(format!("{}[]", format_type(ty.element, modifier, context)?))
        };
    }
    if let Some(ty) = super::functions::input_functions()
        .map(|(ty, _)| ty)
        .find(|ty| ty.oid() as u32 == oid)
    {
        return match ty {
            Type::Array(element) => Ok(format!("{}[]", format_builtin(element.ty(), modifier)?)),
            _ => format_builtin(ty, modifier),
        };
    }
    let registry = context
        .enums
        .unwrap_or_else(|| super::enums::empty_registry());
    if let Some((&base, _)) = registry
        .definitions
        .iter()
        .find(|(_, d)| d.range_array_oid == Some(oid))
    {
        return Ok(format!("{}[]", format_type(base, None, context)?));
    }
    if let Some(super::array::Element::UserMultiRange(kind, _)) = registry.enum_array(oid) {
        return Ok(format!(
            "{}[]",
            format_type(kind.oid() as u32, None, context)?
        ));
    }
    if let Some(
        super::array::Element::Enum(element, _) | super::array::Element::Composite(element, _),
    ) = registry.enum_array(oid)
    {
        return Ok(format!("{}[]", format_type(element, None, context)?));
    }
    if let Some(super::array::Element::Domain(d)) = registry.enum_array(oid) {
        return Ok(format!("{}[]", format_type(d.oid() as u32, None, context)?));
    }
    if let Some((name, _)) = registry.base.row_types.iter().find(|(_, ids)| ids.1 == oid) {
        return Ok(super::regclass::quote(name));
    }
    let name = if let Some(definition) = registry.definitions.get(&oid) {
        if definition.composite_schema.is_some() {
            return Ok(super::base::name(Type::Composite(oid), registry));
        }
        let mut name = super::regclass::quote(&definition.name);
        if let Some(n) = modifier.filter(|n| *n >= 4)
            && matches!(
                registry.base.layout(Type::Base(oid)),
                Ok(super::base::Layout::Widget)
            )
        {
            name.push_str(format_builtin(Type::Numeric, Some(n))?.trim_start_matches("numeric"));
        }
        name
    } else if let Some(kind) = registry.multirange(oid) {
        let def = &registry.definitions[&(kind.range().oid() as u32)];
        if def.companion_schema.is_some() {
            return Ok(def.companion_sql());
        }
        def.companion_sql()
    } else if registry.hstore_oid() == Some(oid) {
        "hstore".into()
    } else {
        let name = if registry.vector.type_oid(Dense) == Some(oid) {
            "vector"
        } else if registry.vector.type_oid(Half) == Some(oid) {
            "halfvec"
        } else {
            return Ok("???".into());
        };
        match modifier {
            Some(n) if n > 0 => format!("{name}({n})"),
            _ => name.into(),
        }
    };
    Ok(
        if super::regtype::visible(oid, context) == Value::Bool(false) {
            format!("public.{name}")
        } else {
            name
        },
    )
}

fn format_builtin(ty: Type, modifier: Option<i32>) -> Result<String> {
    use super::discovery::Kind::{Bpchar, Interval, Time};
    let n = modifier.unwrap_or(-1);
    Ok(match ty {
        Type::Domain(domain) => format!("information_schema.{}", domain.name()),
        Type::Any => "\"any\"".into(),
        Type::Bit(_) if n < 0 && modifier.is_some() => "\"bit\"".into(),
        Type::Scalar(Bpchar) if n < 0 && modifier.is_some() => "bpchar".into(),
        Type::Bit(_) | Type::Varbit(_) if n >= 0 => format!("{}({n})", ty.display_name()),
        Type::Varchar(_) | Type::Scalar(Bpchar) if n > 4 => {
            format!("{}({})", ty.display_name(), n - 4)
        }
        Type::Numeric if n >= 4 => {
            // Numeric packs a precision and a signed 11-bit scale after VARHDRSZ.
            let precision = (n - 4) >> 16;
            let scale = (((n - 4) & 0x7ff) ^ 1024) - 1024;
            format!("numeric({precision},{scale})")
        }
        Type::Timetz(_) if n >= 0 => format!("time({n}) with time zone"),
        Type::Scalar(Time) if n >= 0 => format!("time({n}) without time zone"),
        Type::Timestamp(_) if n >= 0 => format!("timestamp({n}) without time zone"),
        Type::Timestamptz(_) if n >= 0 => format!("timestamp({n}) with time zone"),
        Type::Scalar(Interval) if n >= 0 => interval(n)?,
        _ => ty.display_name().into(),
    })
}

pub(super) fn interval(modifier: i32) -> Result<String> {
    // PostgreSQL datetime.h field masks occupy the high half of interval typmods.
    let fields = match modifier >> 16 {
        0x0004 => " year",
        0x0002 => " month",
        0x0008 => " day",
        0x0400 => " hour",
        0x0800 => " minute",
        0x1000 => " second",
        0x0006 => " year to month",
        0x0408 => " day to hour",
        0x0c08 => " day to minute",
        0x1c08 => " day to second",
        0x0c00 => " hour to minute",
        0x1c00 => " hour to second",
        0x1800 => " minute to second",
        0x7fff => "",
        _ => {
            return Err(SqlError::new(
                "XX000",
                format!("invalid INTERVAL typmod: 0x{modifier:x}"),
            ));
        }
    };
    Ok(match modifier & 0xffff {
        0xffff => format!("interval{fields}"),
        precision => format!("interval{fields}({precision})"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{bind, regclass::RelationNames};

    #[test]
    fn get_expr_uses_the_native_tree_and_statement_relation_snapshot() {
        let mut names = RelationNames::default();
        names.names.insert("notes".into(), 16384);
        let context = EvaluationContext::default().with_relations(&names);
        let column = |i, ty| Bound {
            kind: Kind::Column(i),
            ty,
            label: String::new(),
        };
        let expr = bind(
            Function::PgGetExpr,
            column(0, Type::PgNodeTree),
            column(1, Type::Oid),
            None,
            "pg_get_expr",
            1,
        )
        .unwrap();
        let tree = Value::Text("'note'::text".into());
        for (value, oid, expected) in [
            (tree.clone(), Value::Integer(16384), tree.clone()),
            (tree.clone(), Value::Integer(0), tree.clone()),
            (tree.clone(), Value::Integer(99999), Value::Null),
            (tree, Value::Null, Value::Null),
            (Value::Null, Value::Integer(16384), Value::Null),
        ] {
            assert_eq!(
                bind::evaluate(&expr, &[value, oid], &[], context).unwrap(),
                expected
            );
        }
    }
}
