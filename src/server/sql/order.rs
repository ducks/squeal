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

// Use a boolean key ahead of a plain column so ordinary sort and limit
// processing share the requested null placement. Never evaluate a volatile
// expression twice or treat an ordered index as satisfying this extra key.
pub(super) fn place_nulls(
    keys: Vec<(Key, bool)>,
    syntax: &[(Expr, bool)],
    projections: &[Bound],
) -> Result<Vec<(Key, bool)>> {
    let mut placed = Vec::with_capacity(keys.len());
    for ((key, desc), (expr, _)) in keys.into_iter().zip(syntax) {
        if matches!(expr.kind, ExprKind::ReverseNullOrder(_)) {
            let bound = match &key {
                Key::Output(i) => &projections[*i],
                Key::Expression(e) => e,
            };
            if !matches!(bound.kind, bind::Kind::Column(_)) || bound.ty == Type::Record {
                return Err(
                    SqlError::new("0A000", "nondefault NULLS ordering requires a column")
                        .at(expr.position),
                );
            }
            let is_null = Bound {
                kind: bind::Kind::Is(Box::new(bound.clone()), None, false),
                ty: Type::Bool,
                label: "?column?".into(),
            };
            placed.push((Key::Expression(is_null), !desc));
        }
        placed.push((key, desc));
    }
    Ok(placed)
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

// Use bound key types so leading NULLs cannot change the algorithm.
pub(super) fn sort<T>(
    rows: &mut [T],
    keys: &[(Key, bool)],
    projections: &[Bound],
    cmp: impl Fn(&T, &T) -> std::cmp::Ordering + Copy,
) {
    let kind = |key: &Key| match key {
        Key::Expression(expr) => expr.ty,
        Key::Output(i) => projections[*i].ty,
    };
    let partitioned = match keys {
        [(key, _)] => {
            let expression = match key {
                Key::Expression(expr) => expr,
                Key::Output(i) => &projections[*i],
            };
            expression.ty == Type::Inet
                || (expression.ty == Type::Float8
                    && matches!(&expression.kind,bind::Kind::Binary(op,_,_) if op=="<->"))
        }
        [_, _, ..] => keys
            .iter()
            .all(|(key, _)| matches!(kind(key), Type::Float4 | Type::Float8)),
        [] => return,
    };
    if partitioned {
        partition_sort(rows, cmp)
    } else {
        rows.sort_by(cmp)
    }
}

// PostgreSQL 18.7 sort_template.h packs ties into the middle partition.
// Above 40 elements the pivot is a median of three sample medians.
pub(super) fn partition_sort<T>(
    mut rows: &mut [T],
    cmp: impl Fn(&T, &T) -> std::cmp::Ordering + Copy,
) {
    loop {
        let n = rows.len();
        if n < 7 {
            rows.sort_by(cmp);
            return;
        }
        if rows.is_sorted_by(|a, b| cmp(a, b).is_le()) {
            return;
        }
        let m = n / 2;
        let last = n - 1;
        let lt = |a: usize, b: usize| cmp(&rows[a], &rows[b]).is_lt();
        let median = |a, b, c| {
            if lt(a, b) {
                if lt(b, c) {
                    b
                } else if lt(a, c) {
                    c
                } else {
                    a
                }
            } else if lt(c, b) {
                b
            } else if lt(a, c) {
                a
            } else {
                c
            }
        };
        let pivot = if n == 7 {
            m
        } else if n <= 40 {
            median(0, m, last)
        } else {
            let d = n / 8;
            median(
                median(0, d, 2 * d),
                median(m - d, m, m + d),
                median(last - 2 * d, last - d, last),
            )
        };
        rows.swap(0, pivot);
        let (mut a, mut b, mut c, mut d) = (1, 1, n - 1, n - 1);
        loop {
            while b <= c {
                let ord = cmp(&rows[b], &rows[0]);
                if ord.is_gt() {
                    break;
                }
                if ord.is_eq() {
                    rows.swap(a, b);
                    a += 1;
                }
                b += 1;
            }
            while b <= c {
                let ord = cmp(&rows[c], &rows[0]);
                if ord.is_lt() {
                    break;
                }
                if ord.is_eq() {
                    rows.swap(c, d);
                    d -= 1;
                }
                c -= 1;
            }
            if b > c {
                break;
            }
            rows.swap(b, c);
            b += 1;
            c -= 1;
        }
        let left = b - a;
        let right = d - c;
        let k = a.min(left);
        for i in 0..k {
            rows.swap(i, b - k + i)
        }
        let k = (n - 1 - d).min(right);
        for i in 0..k {
            rows.swap(b + i, n - k + i)
        }

        // Only recurse into the smaller partition, bounding stack use even
        // when the pivot repeatedly lands near one edge.
        let (prefix, hi) = rows.split_at_mut(n - right);
        let lo = &mut prefix[..left];
        let (small, large) = if left <= right { (lo, hi) } else { (hi, lo) };
        if small.len() > 1 {
            partition_sort(small, cmp);
        }
        if large.len() <= 1 {
            return;
        }
        rows = large;
    }
}
