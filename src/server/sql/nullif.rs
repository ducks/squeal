use super::{
    bind::{self, Bound, Kind},
    types::*,
};

pub fn bind(args: Vec<Bound>, positions: &[usize], position: usize) -> Result<Bound> {
    let [mut left, mut right]: [Bound; 2] = args
        .try_into()
        .map_err(|_| SqlError::new("42601", "NULLIF requires two arguments").at(position))?;
    if left.ty == Type::Cstring || right.ty == Type::Cstring {
        return Err(SqlError::new("42883", "operator does not exist for cstring").at(position));
    }
    super::array_cast::require_concrete(left.ty)?;
    super::array_cast::require_concrete(right.ty)?;
    super::json::no_operator(left.ty, right.ty, "=", position)?;
    let (left_type, right_type) = match (left.ty.string_cast_type(), right.ty.string_cast_type()) {
        (
            Type::Regproc,
            Type::Regproc | Type::Oid | Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown,
        )
        | (Type::Oid | Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown, Type::Regproc) => {
            (Type::Oid, Type::Oid)
        }
        (Type::Timestamp(_), Type::Timestamp(_)) => (left.ty, right.ty),
        (Type::Array(a), Type::Array(b)) if a.base() == b.base() => (left.ty, right.ty),
        (Type::Float8, Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Int2 | Type::Int4 | Type::Int8, Type::Float8) => (Type::Float8, Type::Float8),
        (Type::Unknown, Type::Unknown) => (Type::Text, Type::Text),
        (Type::Unknown, Type::Timestamp(_)) => (Type::Timestamp(None), right.ty),
        (Type::Timestamp(_), Type::Unknown) => (left.ty, Type::Timestamp(None)),
        (Type::Unknown, t) | (t, Type::Unknown) => (t, t),
        // PostgreSQL has cross-width integer equality operators; the first type stays intact.
        (Type::Int2 | Type::Int4 | Type::Int8, Type::Int2 | Type::Int4 | Type::Int8) => {
            (left.ty, right.ty)
        }
        (Type::Name, Type::Text) | (Type::Text, Type::Name) => {
            (left.ty.string_cast_type(), right.ty.string_cast_type())
        }
        (Type::Char, Type::Text) | (Type::Text, Type::Char) => (Type::Text, Type::Text),
        (Type::Char, Type::Name) => (Type::Text, Type::Name),
        (Type::Name, Type::Char) => (Type::Name, Type::Text),
        (Type::Oid, Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Int2 | Type::Int4 | Type::Int8, Type::Oid) => (Type::Oid, Type::Oid),
        (a, b) if a == b => (a, b),
        (a, b) => {
            return Err(SqlError::new(
                "42883",
                format!("operator does not exist: {} = {}", a.display_name(), b.display_name()),
            )
            .at(position)
            .hint("No operator matches the given name and argument types. You might need to add explicit type casts."));
        }
    };
    left = bind::coerce(left, left_type)
        .map_err(|error| error.at(positions.first().copied().unwrap_or(position)))?;
    right = bind::coerce(right, right_type)
        .map_err(|error| error.at(positions.get(1).copied().unwrap_or(position)))?;
    Ok(Bound {
        ty: left.ty,
        kind: Kind::NullIf(Box::new(left), Box::new(right)),
        label: "nullif".into(),
    })
}

pub fn evaluate(
    left: &Bound,
    right: &Bound,
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let left = bind::evaluate(left, row, parameters, context)?;
    let right = bind::evaluate(right, row, parameters, context)?;
    if left != Value::Null && right != Value::Null && left == right {
        Ok(Value::Null)
    } else {
        Ok(left)
    }
}
