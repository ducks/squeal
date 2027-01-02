use super::{Expr, ExprKind, Item, Result, Select, Source, SqlError};

pub(in super::super) fn local(source: &Source, name: &str) -> bool {
    match source {
        Source::Table(table, alias) | Source::Only(table, alias) => {
            alias.as_ref().unwrap_or(&table.name) == name
        }
        Source::Join(left, right, ..) | Source::Using(left, right, ..) => {
            local(left, name) || local(right, name)
        }
        Source::Derived(_, Some(alias), ..)
        | Source::Recursive(_, _, alias)
        | Source::Working(alias)
        | Source::Series(alias, _)
        | Source::Subscripts(alias, _)
        | Source::TableFunction(_, _, alias, _)
        | Source::PartitionOrdinal(_, _, alias, _)
        | Source::Function(alias, _) => alias == name,
        _ => false,
    }
}

// Some(false) denotes a constant, Some(true) needs an outer row.
// An inner reference or an unsupported expression prevents lifting.
fn outer_expression(
    expr: &Expr,
    sources: &[Source],
    bare_outer: &impl Fn(&str) -> bool,
) -> Option<bool> {
    match &expr.kind {
        ExprKind::Literal(..) => Some(false),
        ExprKind::Column(Some(name), _) => {
            (!sources.iter().any(|s| local(s, name))).then_some(true)
        }
        ExprKind::Column(None, name) => bare_outer(name).then_some(true),
        ExprKind::Cast(value, ..) => outer_expression(value, sources, bare_outer),
        ExprKind::Binary(op, a, b) if op == "||" => {
            let left = outer_expression(a, sources, bare_outer)?;
            let right = outer_expression(b, sources, bare_outer)?;
            Some(left || right)
        }
        _ => None,
    }
}

// Move only conjunctive equality probes out of the inner WHERE clause.
// The parser knows qualified names. Planning can also resolve bare names
// after the inner and outer relation columns are available.
fn extract(
    expr: Expr,
    query: &mut Select,
    outer: &mut Vec<Expr>,
    depth: usize,
    bare_outer: &impl Fn(&str) -> bool,
) -> Result<Option<Expr>> {
    if depth > 64 {
        return Err(SqlError::new("54000", "expression nesting limit exceeded"));
    }
    let position = expr.position;
    let ExprKind::Binary(op, left, right) = expr.kind else {
        return Ok(Some(expr));
    };
    if op == "and" {
        let left = extract(*left, query, outer, depth + 1, bare_outer)?;
        let right = extract(*right, query, outer, depth + 1, bare_outer)?;
        return Ok(match (left, right) {
            (Some(a), Some(b)) => Some(Expr {
                position,
                kind: ExprKind::Binary(op, Box::new(a), Box::new(b)),
            }),
            (a, b) => a.or(b),
        });
    }
    let foreign = |e: &Expr| outer_expression(e, &query.sources, bare_outer) == Some(true);
    if op == "=" && foreign(&left) != foreign(&right) {
        if outer.len() >= 32 {
            return Err(SqlError::new(
                "54000",
                "EXISTS correlation key limit exceeded",
            ));
        }
        let (key, probe) = if foreign(&left) {
            (right, left)
        } else {
            (left, right)
        };
        query.items.push(Item::Expr(*key, None));
        outer.push(*probe);
        return Ok(None);
    }
    Ok(Some(Expr {
        position,
        kind: ExprKind::Binary(op, left, right),
    }))
}

pub(super) fn keys(query: &mut Select) -> Result<Vec<Expr>> {
    if !query.unions.is_empty() {
        return Err(SqlError::new(
            "0A000",
            "EXISTS with set operations is not supported",
        ));
    }
    let mut outer = Vec::new();
    extend_keys(query, &mut outer, |_| false)?;
    Ok(outer)
}

pub(in super::super) fn extend_keys(
    query: &mut Select,
    outer: &mut Vec<Expr>,
    bare_outer: impl Fn(&str) -> bool,
) -> Result<()> {
    if let Some(filter) = query.filter.take() {
        query.filter = extract(filter, query, outer, 0, &bare_outer)?;
    }
    if !outer.is_empty()
        && (query.offset.is_some()
            || query.limit.is_some()
            || query.having.is_some()
            || !query.group_by.is_empty())
    {
        return Err(SqlError::new(
            "0A000",
            "correlated EXISTS with grouping or pagination is not supported",
        ));
    }
    query.exists_keys = Some(outer.len());
    Ok(())
}
