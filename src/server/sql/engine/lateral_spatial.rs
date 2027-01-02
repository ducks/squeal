use super::*;
use crate::sql::{
    geometry::spatial::{BOX, POINT},
    order::Key,
    regclass::quote,
};

pub(super) struct Path<'a> {
    pub key: &'a Bound,
    pub covering: bool,
    table: &'a str,
    index: &'a str,
    column: &'a str,
    predicate: usize,
    search: usize,
    corner: i64,
}

pub(super) fn path<'a>(query: &'a PreparedSelect<'_>) -> Option<Path<'a>> {
    let [
        SourcePlan {
            kind: SourceKind::Table(table, name),
            ..
        },
    ] = query.plans.as_slice()
    else {
        return None;
    };
    let Kind::Binary(op, left, right) = &query.filter.as_ref()?.kind else {
        return None;
    };
    let (Kind::Column(column), Kind::Parameter(probe)) = (&left.kind, &right.kind) else {
        return None;
    };
    if op != "<@" || right.ty != BOX || !matches!(left.ty, POINT | BOX) {
        return None;
    }
    let [(Key::Expression(key), false)] = query.order.as_slice() else {
        return None;
    };
    let Kind::Binary(distance, source, target) = &key.kind else {
        return None;
    };
    let Kind::Binary(subscript, outer, offset) = &target.kind else {
        return None;
    };
    let (Kind::Parameter(search), Kind::Literal(Value::Integer(corner))) =
        (&outer.kind, &offset.kind)
    else {
        return None;
    };
    if distance != "<->"
        || !matches!(source.kind,Kind::Column(i) if i==*column)
        || subscript != "[]"
        || outer.ty != BOX
    {
        return None;
    }
    let index = table
        .gist_indexes
        .iter()
        .find(|idx| !idx.partitioned && idx.column == *column)?;
    Some(Path {
        key,
        covering: query
            .projections
            .iter()
            .all(|p| matches!(p.kind,Kind::Column(i) if i==*column)),
        table: name,
        index: &index.name,
        column: &table.columns[*column].name,
        predicate: query.outer_parameters.get(*probe)?.0,
        search: query.outer_parameters.get(*search)?.0,
        corner: *corner,
    })
}

pub(super) fn expand(
    query: &PreparedSelect<'_>,
    rows: Vec<Vec<Value>>,
    context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    let mut result = Vec::new();
    let mut bytes = 0;
    for input in rows {
        context.check_timeout()?;
        let args = query
            .outer_parameters
            .iter()
            .map(|(i, _)| input[*i].clone())
            .collect::<Vec<_>>();
        query.visit_rows(&args, context, &mut |row| {
            if result.len() == MAX_ROWS {
                return Err(limit("lateral row limit exceeded"));
            }
            for value in input.iter().chain(row) {
                bytes = write::budget(bytes, value.bytes())?;
            }
            result.push(input.iter().chain(row).cloned().collect());
            Ok(true)
        })?;
    }
    Ok(result)
}

pub(super) fn explain_plan(
    query: &PreparedSelect<'_>,
    context: EvaluationContext,
) -> Result<Option<Output>> {
    let [
        SourcePlan {
            kind: SourceKind::Derived(values, false),
            ..
        },
        SourcePlan {
            kind: SourceKind::Derived(inner, false),
            ..
        },
    ] = query.plans.as_slice()
    else {
        return Ok(None);
    };
    if values.union.is_none()
        || inner.outer_parameters.is_empty()
        || !context.scans.indexscan
        || context.scans.seqscan
        || !query.order.is_empty()
        || !query.aggregates.is_empty()
        || query.filter.is_some()
        || query.count.is_some()
        || query.offset.is_some()
        || inner.offset.is_some()
    {
        return Ok(None);
    }
    let Some(p) = path(inner) else {
        return Ok(None);
    };
    let mut lines = Vec::new();
    explain::node(&mut lines, 0, "Nested Loop");
    explain::node(&mut lines, 1, r#"Values Scan on "*VALUES*""#);
    let mut depth = 1;
    if inner.count.is_some() {
        explain::node(&mut lines, depth, "Limit");
        depth += 1;
    }
    let scan = if p.covering && context.scans.indexonlyscan {
        "Index Only Scan"
    } else {
        "Index Scan"
    };
    explain::node(
        &mut lines,
        depth,
        &format!("{scan} using {} on {}", quote(p.index), quote(p.table)),
    );
    explain::detail(
        &mut lines,
        depth,
        "Index Cond",
        &format!(
            r#"({} <@ "*VALUES*".column{})"#,
            quote(p.column),
            p.predicate + 1
        ),
    );
    explain::detail(
        &mut lines,
        depth,
        "Order By",
        &format!(
            r#"({} <-> ("*VALUES*".column{})[{}])"#,
            quote(p.column),
            p.search + 1,
            p.corner
        ),
    );
    Ok(Some(explain::output(lines)))
}
