use super::super::{
    array::{Array, Dimension, Element},
    discovery::Kind::Int2Vector,
    parser::ExprKind,
};
use super::*;

pub(in crate::sql) fn bind(
    query: &Select,
    alias: Option<String>,
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    context: BindingContext,
) -> Result<Bound> {
    let unsupported = || {
        SqlError::new(
            "0A000",
            "expected one expression over generate_subscripts(array, 1) ordered by its subscript",
        )
    };
    let ([Source::Subscripts(name, args)], [Item::Expr(projection, _)]) =
        (query.sources.as_slice(), query.items.as_slice())
    else {
        return Err(unsupported());
    };
    if query.distinct
        || query.filter.is_some()
        || !query.unions.is_empty()
        || !query.memberships.is_empty()
        || query.having.is_some()
        || !query.group_by.is_empty()
        || query.limit.is_some()
        || query.offset.is_some()
    {
        return Err(unsupported());
    }
    let [
        input,
        Expr {
            kind: ExprKind::Literal(Value::Integer(1), Type::Int4),
            ..
        },
    ] = args.as_slice()
    else {
        return Err(unsupported());
    };
    let descending = match query.order.as_slice() {
        [] => false,
        [
            (
                Expr {
                    kind: ExprKind::Column(None, key),
                    ..
                },
                desc,
            ),
        ] if key == name => *desc,
        _ => return Err(unsupported()),
    };
    let source = bind::bind_with_aliases(input, columns, aliases, context)?;
    if !matches!(source.ty, Type::Scalar(Int2Vector) | Type::Array(_)) {
        return Err(unsupported());
    }
    let mut scope = columns.to_vec();
    scope.push(Column {
        qualifier: Some(name.clone()),
        name: name.clone(),
        ty: Type::Int4,
    });
    let value = bind::bind_with_aliases(projection, &scope, aliases, context)?;
    let element = Element::from_type(value.ty).ok_or_else(unsupported)?;
    Ok(Bound {
        kind: Kind::Subscripts(Box::new(source), Box::new(value), descending),
        ty: Type::Array(element),
        label: alias.unwrap_or_else(|| "array".into()),
    })
}

pub(in super::super) fn evaluate(
    source: &Bound,
    projection: &Bound,
    descending: bool,
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let (lower, length) = match bind::evaluate(source, row, parameters, context)? {
        Value::Null => (1, 0),
        Value::Scalar(Int2Vector, text) => (0, text.split_ascii_whitespace().count()),
        Value::Array(array) => array
            .dimensions
            .first()
            .map_or((1, 0), |d| (d.lower, d.length)),
        _ => return Err(SqlError::new("XX000", "invalid subscript input")),
    };
    if length > MAX_ROWS {
        return Err(limit("subscript row limit exceeded"));
    }
    let element =
        Element::from_type(projection.ty).ok_or_else(|| limit("invalid subscript output type"))?;
    let mut values = Vec::with_capacity(length);
    let mut scope = row.to_vec();
    let mut bytes = 0;
    for i in 0..length {
        let offset = if descending { length - 1 - i } else { i };
        scope.push(Value::Integer(i64::from(lower) + offset as i64));
        let value = bind::evaluate(projection, &scope, parameters, context)?;
        scope.pop();
        bytes = write::budget(bytes, value.bytes() + std::mem::size_of::<Value>())?;
        values.push(value);
    }
    let dimensions = if length == 0 {
        vec![]
    } else {
        vec![Dimension { lower: 1, length }]
    };
    let array = Array {
        element,
        dimensions,
        values,
    };
    if !super::super::array::valid(&array, element) {
        return Err(limit("invalid subscript result array"));
    }
    Ok(Value::Array(Box::new(array)))
}
