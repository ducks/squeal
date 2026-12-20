use super::{
    bind::{Bound, Kind, coerce_with_context},
    types::*,
};

pub fn identity_valid(extension: u32, function: u32, registry: &super::enums::Registry) -> bool {
    registry.unaccent.as_ref().is_some_and(|u| {
        u.extension_oid == extension && u.functions.get("unaccent") == Some(&function)
    })
}

pub fn bind(name: &str, args: Vec<Bound>, context: BindingContext) -> Result<Bound> {
    let (schema, local) = name
        .split_once('.')
        .map_or((None, name), |(s, n)| (Some(s), n));
    let missing = || {
        SqlError::new(
            "42883",
            format!("function {name} does not exist for these argument types"),
        )
    };
    let installed = context
        .enums
        .and_then(|r| r.unaccent.as_ref())
        .filter(|_| context.search_path.public_visible(schema))
        .ok_or_else(missing)?;
    if args.len() == 2 {
        return Err(SqlError::new(
            "0A000",
            "explicit unaccent dictionaries are not supported",
        ));
    }
    if args.len() != 1
        || !matches!(
            args[0].ty,
            Type::Unknown | Type::Text | Type::Name | Type::Varchar(_)
        )
    {
        return Err(missing());
    }
    let args = args
        .into_iter()
        .map(|arg| coerce_with_context(arg, Type::Text, context))
        .collect::<Result<Vec<_>>>()?;
    Ok(Bound {
        ty: Type::Text,
        label: local.into(),
        kind: Kind::UnaccentCall(
            installed.extension_oid,
            installed.functions["unaccent"],
            args,
        ),
    })
}

pub fn evaluate(
    extension: u32,
    function: u32,
    args: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    if !context
        .enums
        .is_some_and(|r| identity_valid(extension, function, r))
    {
        return Err(SqlError::new(
            "42704",
            "unaccent function identity no longer exists",
        ));
    }
    match args {
        [Value::Null] => Ok(Value::Null),
        [Value::Text(text)] => Ok(Value::Text(super::unaccent::transform(text)?)),
        _ => Err(SqlError::new(
            "XX000",
            "invalid bound unaccent function values",
        )),
    }
}
