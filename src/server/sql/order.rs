use super::bind::{self, Bound, Column};
use super::parser::{Expr, ExprKind};
use super::types::*;
use std::collections::BTreeMap;

pub(super) fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
    use super::discovery::Kind::{Interval, OidVector};
    use std::cmp::Ordering;
    match (a, b) {
        (
            Value::Scalar(super::discovery::Kind::Xid8, a),
            Value::Scalar(super::discovery::Kind::Xid8, b),
        ) => (a.len(), a).cmp(&(b.len(), b)),
        (Value::Scalar(Interval, a), Value::Scalar(Interval, b)) => {
            super::clock_types::compare(a, b)
        }
        (Value::RawText(a), Value::Text(b)) => a.as_slice().cmp(b.as_bytes()),
        (Value::Text(a), Value::RawText(b)) => a.as_bytes().cmp(b),
        (
            Value::Scalar(super::discovery::Kind::Cidr, a),
            Value::Scalar(super::discovery::Kind::Cidr, b),
        ) => {
            // CIDR values are stored as validated, canonical network strings.
            let network = |s: &str| super::inet::input(s).expect("validated CIDR");
            network(a).cmp(&network(b))
        }
        (Value::Null, Value::Null) => Ordering::Equal,
        (
            Value::Scalar(super::discovery::Kind::Money, a),
            Value::Scalar(super::discovery::Kind::Money, b),
        ) => super::money::compare(a, b),
        (Value::Null, _) => Ordering::Greater,
        (_, Value::Null) => Ordering::Less,
        (Value::Scalar(OidVector, a), Value::Scalar(OidVector, b)) => {
            super::discovery::oid_vector_order(a, b)
        }
        _ => a.cmp(b),
    }
}

#[derive(PartialEq)]
pub enum Key {
    Output(usize),
    Expression(Bound),
}

pub fn bind(
    expr: &Expr,
    projections: &[Bound],
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    context: BindingContext,
) -> Result<Key> {
    match &expr.kind {
        ExprKind::Column(None, name) => {
            let mut matches = projections
                .iter()
                .enumerate()
                .filter(|(_, p)| p.label == *name);
            if let Some((index, first)) = matches.next() {
                if matches.any(|(_, p)| p != first) {
                    return Err(SqlError::new(
                        "42702",
                        format!("ORDER BY \"{name}\" is ambiguous"),
                    )
                    .at(expr.position));
                }
                require_ordering(first.ty, expr.position)?;
                return Ok(Key::Output(index));
            }
        }
        ExprKind::Literal(value, ty) => {
            if let (Value::Integer(n), Type::Int4) = (value, ty) {
                if *n > 0 && (*n as usize) <= projections.len() {
                    require_ordering(projections[*n as usize - 1].ty, expr.position)?;
                    return Ok(Key::Output(*n as usize - 1));
                }
                return Err(SqlError::new(
                    "42P10",
                    format!("ORDER BY position {n} is not in select list"),
                )
                .at(expr.position));
            }
            return Err(
                SqlError::new("42601", "non-integer constant in ORDER BY").at(expr.position)
            );
        }
        _ => {}
    }
    let bound = bind::bind_with_aliases(expr, columns, aliases, context)?;
    require_ordering(bound.ty, expr.position)?;
    Ok(match projections.iter().position(|p| *p == bound) {
        Some(index) => Key::Output(index),
        None => Key::Expression(if bound.ty == Type::Unknown {
            bind::coerce(bound, Type::Text)?
        } else {
            bound
        }),
    })
}

pub(super) fn require_ordering(ty: Type, position: usize) -> Result<()> {
    if matches!(
        ty,
        super::money::TYPE
            | super::clock_types::INTERVAL
            | Type::Scalar(super::discovery::Kind::OidVector)
            | Type::Scalar(super::discovery::Kind::Cidr)
    ) {
        return Ok(());
    }
    super::array_cast::require_concrete(ty)?;
    if matches!(ty, Type::PgNodeTree | Type::Cstring | Type::Json) {
        return Err(SqlError::new(
            "42883",
            format!(
                "could not identify an ordering operator for type {}",
                ty.name()
            ),
        )
        .at(position)
        .hint("Use an explicit ordering operator or modify the query."));
    }
    Ok(())
}

impl Key {
    pub fn require_output(self, position: usize) -> Result<Self> {
        match self {
            Self::Output(_) => Ok(self),
            Self::Expression(_) => Err(SqlError::new(
                "42P10",
                "for SELECT DISTINCT, ORDER BY expressions must appear in select list",
            )
            .at(position)),
        }
    }

    pub fn evaluate(
        &self,
        row: &[Value],
        projected: &[Value],
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        match self {
            Self::Output(index) => Ok(projected[*index].clone()),
            Self::Expression(expr) => bind::evaluate(expr, row, parameters, context),
        }
    }
}
