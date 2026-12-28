use super::{
    array::{Array, Dimension, Element},
    bind::{Bound, Kind, coerce_with_context},
    functions::Function,
    types::*,
};

pub(super) fn bind(
    name: &str,
    function: Function,
    inputs: Vec<Bound>,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let invalid = || {
        let args = inputs
            .iter()
            .map(|arg| match arg.ty {
                Type::Enum(oid) => super::regtype::output(oid, context.evaluation()),
                ty => ty.display_name().to_owned(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        SqlError::new("42883",format!("function {name}({args}) does not exist"))
            .hint("No function matches the given name and argument types. You might need to add explicit type casts.").at(position)
    };
    if inputs.len() != 1 && !(function == Function::EnumRange && inputs.len() == 2) {
        return Err(invalid());
    }
    let oid = inputs
        .iter()
        .find_map(|a| {
            if let Type::Enum(id) = a.ty {
                Some(id)
            } else {
                None
            }
        })
        .ok_or_else(invalid)?;
    if !inputs
        .iter()
        .all(|a| a.ty == Type::Unknown || a.ty == Type::Enum(oid))
    {
        return Err(invalid());
    }
    let ty = if function == Function::EnumRange {
        Type::Array(
            context
                .enums
                .and_then(|r| r.array_element(oid))
                .ok_or_else(|| SqlError::new("0A000", "enum has no registered array type"))?,
        )
    } else {
        Type::Enum(oid)
    };
    let args = inputs
        .into_iter()
        .map(|i| coerce_with_context(i, Type::Enum(oid), context))
        .collect::<Result<_>>()?;
    Ok(Bound {
        ty,
        kind: Kind::EnumFunction(function, args),
        label: name.into(),
    })
}

pub(super) fn evaluate(
    function: Function,
    ty: Type,
    values: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let oid = match ty {
        Type::Enum(id) | Type::Array(Element::Enum(id, _)) => id,
        _ => return Err(SqlError::new("XX000", "invalid enum function result type")),
    };
    let def = context
        .enums
        .and_then(|r| r.definition(oid))
        .ok_or_else(|| {
            SqlError::new("42704", format!("enum type with OID {oid} does not exist"))
        })?;
    let value = |i| def.value(oid, i, context.search_path).map(Value::Enum);
    let position = |v| {
        def.position(v)
            .ok_or_else(|| SqlError::new("XX000", "invalid enum_range bound"))
    };
    let len = def.labels.len();
    if let Type::Array(element) = ty {
        let (lo, hi) = match values {
            [_] => (0, len),
            [a, b] => (
                if let Value::Enum(v) = a {
                    position(v)?
                } else {
                    0
                },
                if let Value::Enum(v) = b {
                    position(v)? + 1
                } else {
                    len
                },
            ),
            _ => return Err(SqlError::new("XX000", "invalid enum_range arity")),
        };
        if hi > len || lo > len {
            return Err(SqlError::new("XX000", "invalid enum_range bounds"));
        }
        let values: Vec<_> = (lo..hi).map(value).collect::<Result<_>>()?;
        let dimensions = if values.is_empty() {
            vec![]
        } else {
            vec![Dimension {
                length: values.len(),
                lower: 1,
            }]
        };
        return Ok(Value::Array(Box::new(Array {
            element,
            values,
            dimensions,
        })));
    }
    if len == 0 {
        return Err(SqlError::new(
            "55000",
            format!(
                "enum {} contains no values",
                super::regtype::output(oid, context)
            ),
        ));
    }
    value(if function == Function::EnumFirst {
        0
    } else {
        len - 1
    })
}
