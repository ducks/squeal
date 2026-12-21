use super::{
    bind::{Bound, Kind, coerce_with_context},
    types::*,
    vector_catalog::Kind as VectorKind,
};

pub fn named(name: &str) -> Option<VectorKind> {
    match name {
        "vector_in" => Some(VectorKind::Dense),
        "halfvec_in" => Some(VectorKind::Half),
        _ => None,
    }
}

pub fn identity_valid(
    kind: VectorKind,
    ty: u32,
    function: u32,
    registry: &super::enums::Registry,
) -> bool {
    registry.vector.type_oid(kind) == Some(ty) && registry.vector.input_oid(kind) == Some(function)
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
    let kind = named(local).ok_or_else(missing)?;
    let registry = context
        .enums
        .filter(|_| context.search_path.public_visible(schema))
        .ok_or_else(missing)?;
    let oid = registry.vector.type_oid(kind).ok_or_else(missing)?;
    let function = registry.vector.input_oid(kind).ok_or_else(missing)?;
    if args.len() != 3 {
        return Err(missing());
    }
    let mut values = Vec::new();
    for (arg, target) in args.into_iter().zip([Type::Cstring, Type::Oid, Type::Int4]) {
        if arg.ty != Type::Unknown
            && arg.ty != target
            && !(target == Type::Oid && matches!(arg.ty, Type::Int2 | Type::Int4 | Type::Int8))
            && !(target == Type::Int4 && arg.ty == Type::Int2)
        {
            return Err(missing());
        }
        values.push(coerce_with_context(arg, target, context)?);
    }
    let ty = match kind {
        VectorKind::Dense => Type::Vector(super::vector_type::VectorType {
            oid,
            dimensions: None,
        }),
        VectorKind::Half => Type::Halfvec(super::halfvec_type::HalfvecType {
            oid,
            dimensions: None,
        }),
    };
    Ok(Bound {
        ty,
        label: local.into(),
        kind: Kind::VectorInput(kind, oid, function, values),
    })
}

pub fn evaluate(
    kind: VectorKind,
    oid: u32,
    function: u32,
    args: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    if !context
        .enums
        .is_some_and(|r| identity_valid(kind, oid, function, r))
    {
        return Err(SqlError::new(
            "42704",
            "vector input function identity no longer exists",
        ));
    }
    if args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let [Value::Text(text), Value::Integer(_), Value::Integer(dim)] = args else {
        return Err(SqlError::new(
            "XX000",
            "invalid vector input function arguments",
        ));
    };
    let (value, dimensions) = match kind {
        VectorKind::Dense => {
            let v = super::vector::input(text)?;
            let n = v.dimensions();
            (Value::Vector(v), n)
        }
        VectorKind::Half => {
            let v = super::halfvec::input(text)?;
            let n = v.dimensions();
            (Value::Halfvec(v), n)
        }
    };
    if *dim != -1 && *dim != dimensions as i64 {
        return Err(SqlError::new(
            "22000",
            format!("expected {dim} dimensions, not {dimensions}"),
        ));
    }
    Ok(value)
}
