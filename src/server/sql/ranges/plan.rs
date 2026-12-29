//! Simplify containment against bound, canonical range constants.
use super::{Definition, Kind as RangeKind, Upper, calls::Op};
use crate::sql::{
    bind::{self, Bound, Kind},
    types::{Type, Value},
};

pub(in crate::sql) fn current_date(expr: &Bound) -> bool {
    matches!(&expr.kind, Kind::Cast(input, _) if expr.ty == Type::Date
        && expr.label == "current_date" && matches!(input.kind, Kind::TransactionTimestamp(None)))
}

pub(in crate::sql) fn simplify(expr: &mut Bound) {
    let Kind::RangeCall(op, args) = &expr.kind else {
        return;
    };
    let (range, element) = match op {
        Op::ElementContained => (&args[1], &args[0]),
        Op::ContainsElement => (&args[0], &args[1]),
        _ => return,
    };
    let Kind::Literal(Value::Range(range)) = &range.kind else {
        return;
    };
    let pattern = matches!(
        range.kind,
        RangeKind::User(_, Definition::TextPattern | Definition::TextPatternC)
    ) && matches!(element.kind, Kind::Column(_));
    // Restrict duplication to inexpensive expressions. PostgreSQL folds
    // empty and wholly unbounded constant ranges even for a nullable column.
    if !pattern
        && (!matches!(range.kind, RangeKind::Date | RangeKind::Timestamptz)
            || !(current_date(element)
                || matches!(
                    element.kind,
                    Kind::TransactionTimestamp(_) | Kind::ClockTimestamp
                )))
    {
        return;
    }
    let Some(bounds) = &range.bounds else {
        expr.kind = Kind::Literal(Value::Bool(false));
        return;
    };
    let condition = |op: &str, endpoint: &Value| Bound {
        ty: Type::Bool,
        label: "?column?".into(),
        kind: Kind::Binary(
            if pattern {
                format!("~{op}~")
            } else {
                op.into()
            },
            Box::new(element.clone()),
            Box::new(Bound {
                kind: Kind::Literal(endpoint.clone()),
                ty: range.kind.subtype(),
                label: "?column?".into(),
            }),
        ),
    };
    let lower = bounds
        .lower
        .as_ref()
        .map(|(v, inclusive)| condition(if inclusive.0 { ">=" } else { ">" }, v));
    let upper = match &bounds.upper {
        Upper::Finite(v, inclusive) => Some(condition(if *inclusive { "<=" } else { "<" }, v)),
        Upper::Infinite => None,
    };
    expr.kind = match (lower, upper) {
        (None, None) => Kind::Literal(Value::Bool(true)),
        (Some(single), None) | (None, Some(single)) => single.kind,
        (Some(_), Some(_)) if bind::volatile(element) => return,
        (Some(a), Some(b)) => Kind::Binary("and".into(), Box::new(a), Box::new(b)),
    };
}
