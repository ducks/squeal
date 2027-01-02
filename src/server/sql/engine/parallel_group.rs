use super::*;
use crate::sql::settings::ScanSettings;

fn length_column(expr: &Bound) -> Option<usize> {
    let Kind::CharLength(arg, bind::LengthUnit::Characters) = &expr.kind else {
        return None;
    };
    let arg = match &arg.kind {
        Kind::Cast(inner, _) => inner,
        _ => arg,
    };
    match arg.kind {
        Kind::Column(n) => Some(n),
        _ => None,
    }
}

// Limit parallel scans to immutable grouping keys with no transition state.
pub(super) fn workers(plan: &PreparedSelect<'_>, scans: ScanSettings) -> Option<usize> {
    let [source] = plan.plans.as_slice() else {
        return None;
    };
    let SourceKind::Table(table, _) = &source.kind else {
        return None;
    };
    let [expr] = plan.group_by.as_slice() else {
        return None;
    };
    let column = length_column(expr)?;
    if !scans.hashagg
        || scans.gather_workers == 0
        || !plan.aggregates.is_empty()
        || plan.filter.is_some()
        || plan.having.is_some()
        || !plan.order.is_empty()
        || plan.count.is_some()
        || plan.offset.is_some()
        || plan.distinct
        || plan.window.is_some()
        || plan.union.is_some()
        || !plan.memberships.is_empty()
        || plan
            .projections
            .iter()
            .any(|p| length_column(p) != Some(column))
        || !table.defaults.is_empty()
        || table.rows.len() > MAX_ROWS
        || table.rows.len() < 2
    {
        return None;
    }
    worker_count(table, scans, table.rows.len())
}

pub(super) fn worker_count(table: &Table, scans: ScanSettings, gathered: usize) -> Option<usize> {
    if scans.gather_workers == 0 || !(2..=MAX_ROWS).contains(&table.rows.len()) {
        return None;
    }
    let blocks = table.rows.bytes().div_ceil(8192);
    if blocks < scans.min_table_blocks as usize {
        return None;
    }
    let n = usize::from(scans.gather_workers)
        .min(8)
        .min(table.rows.len());
    let cost =
        f64::from_bits(scans.setup_cost) + f64::from_bits(scans.tuple_cost) * gathered as f64;
    if cost >= (blocks as f64 + table.rows.len() as f64 * 0.01) * (1.0 - 1.0 / (n + 1) as f64) {
        return None;
    }
    Some(n)
}

pub(super) fn explain(plan: &PreparedSelect<'_>, n: usize) -> Result<Output> {
    use crate::sql::regclass::quote;
    let src = &plan.plans[0];
    let SourceKind::Table(_, name) = &src.kind else {
        return Err(explain::unsupported());
    };
    let key = &plan.group_by[0];
    let col = &src.columns[length_column(key).ok_or_else(explain::unsupported)?];
    let mut arg = quote(&col.name);
    if col.ty != Type::Text {
        arg = format!("({arg})::text")
    }
    let expr = format!("length({arg})");
    Ok(explain::output(vec![
        "Finalize HashAggregate".into(),
        format!("  Group Key: ({expr})"),
        "  ->  Gather".into(),
        format!("        Workers Planned: {n}"),
        "        ->  Partial HashAggregate".into(),
        format!("              Group Key: {expr}"),
        format!("              ->  Parallel Seq Scan on {}", quote(name)),
    ]))
}

pub(super) fn scan(
    plan: &PreparedSelect<'_>,
    n: usize,
    parameters: &[Value],
    context: EvaluationContext,
    visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
) -> Result<()> {
    let SourceKind::Table(table, _) = &plan.plans[0].kind else {
        return Err(limit("missing parallel scan source"));
    };
    let expr = &plan.group_by[0];
    let mut groups = std::collections::HashMap::new();
    std::thread::scope(|scope| -> Result<()> {
        let mut handles = Vec::new();
        for chunk in table.rows.chunks(table.rows.len().div_ceil(n)) {
            handles.push(
                std::thread::Builder::new()
                    .spawn_scoped(scope, move || -> Result<_> {
                        let mut partial = std::collections::HashMap::new();
                        for row in chunk {
                            context.check_timeout()?;
                            let key = match bind::evaluate(expr, row, parameters, context)? {
                                Value::Integer(n) => Some(n),
                                Value::Null => None,
                                _ => return Err(limit("unexpected length result")),
                            };
                            partial.entry(key).or_insert(row);
                        }
                        Ok(partial)
                    })
                    .map_err(|_| limit("could not start parallel worker"))?,
            );
        }
        for handle in handles {
            for (key, row) in handle
                .join()
                .map_err(|_| limit("parallel worker failed"))??
            {
                groups.entry(key).or_insert(row);
            }
        }
        Ok(())
    })?;
    for row in groups.into_values() {
        if !visit(row)? {
            break;
        }
    }
    Ok(())
}
