use super::array::Element;
use super::bind::{Bound, Kind, coerce_with_context};
use super::discovery::{vector_element, vector_values};
use super::types::*;

pub(super) fn bind(
    mut array: Bound,
    mut needle: Bound,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let invalid = || {
        SqlError::new(
            "42883",
            format!(
                "function array_position({}, {}) does not exist",
                array.ty.display_name(),
                needle.ty.display_name()
            ),
        )
        .at(position)
    };
    let element = match array.ty {
        Type::Array(element) => element,
        Type::Unknown if needle.ty == Type::Unknown => Element::Text,
        Type::Unknown => Element::from_type(needle.ty.base_type()).ok_or_else(invalid)?,
        ty => vector_element(ty).ok_or_else(invalid)?,
    };
    let target = element.ty().base_type();
    if !matches!(
        target,
        Type::Int2
            | Type::Int4
            | Type::Int8
            | Type::Oid
            | Type::Text
            | Type::Varchar(_)
            | Type::Bool
            | Type::Uuid
            | Type::Bytea
            | Type::Date
    ) {
        return Err(SqlError::new("0A000", "unsupported array_position element type").at(position));
    }
    // All signed integer widths use the same native representation.
    match (target.string_cast_type(), needle.ty.string_cast_type()) {
        (_, Type::Unknown) => needle = coerce_with_context(needle, target, context)?,
        (Type::Int2 | Type::Int4 | Type::Int8, Type::Int2 | Type::Int4 | Type::Int8) => {}
        (Type::Oid, Type::Int2 | Type::Int4 | Type::Int8) => {
            needle = coerce_with_context(needle, Type::Oid, context)?
        }
        (a, b) if a == b => {}
        _ => return Err(invalid()),
    }
    if array.ty == Type::Unknown {
        array = coerce_with_context(array, Type::Array(element), context)?;
    }
    Ok(Bound {
        kind: Kind::ArrayPosition(Box::new(array), Box::new(needle)),
        ty: Type::Int4,
        label: "array_position".into(),
    })
}

pub(super) fn evaluate(array: Value, needle: Value) -> Result<Value> {
    let (lower, values) = match array {
        Value::Null => return Ok(Value::Null),
        Value::Array(array) => match array.dimensions.as_slice() {
            [] => return Ok(Value::Null),
            [dim] => (dim.lower, array.values),
            _ => {
                return Err(SqlError::new(
                    "0A000",
                    "searching for elements in multidimensional arrays is not supported",
                ));
            }
        },
        Value::Scalar(kind, text) if vector_element(Type::Scalar(kind)).is_some() => {
            (0, vector_values(&text)?)
        }
        _ => return Err(SqlError::new("XX000", "invalid array_position operand")),
    };
    Ok(values
        .iter()
        .position(|value| *value == needle)
        .map_or(Value::Null, |i| Value::Integer(i64::from(lower) + i as i64)))
}
