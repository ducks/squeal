//! ORDER BY on an input column can precede target-list expansion.
use super::*;
use crate::sql::{order::Key, settings::ScanSettings};

pub(super) struct Ordered<'a> {
    table: &'a Table,
    function: &'a table_function::Plan,
    column: usize,
    descending: bool,
    index: Option<&'a ordered_index::Definition>,
}

impl<'a> Ordered<'a> {
    pub(super) fn build(query: &'a PreparedSelect<'_>, scans: ScanSettings) -> Option<Self> {
        let [
            SourcePlan {
                kind: SourceKind::Table(table, _),
                ..
            },
            SourcePlan {
                kind: SourceKind::TableFunction(function),
                ..
            },
        ] = query.plans.as_slice()
        else {
            return None;
        };
        let [(key, descending)] = query.order.as_slice() else {
            return None;
        };
        let sort = match key {
            Key::Output(slot) => &query.projections[*slot],
            Key::Expression(expr) => expr,
        };
        let Kind::Column(column) = sort.kind else {
            return None;
        };
        if column >= table.columns.len()
            || function.target_widths.is_empty()
            || query.with_ties
            || query.distinct
            || query.filter.is_some()
            || query.window.is_some()
            || !query
                .projections
                .iter()
                .all(|expr| matches!(expr.kind, Kind::Column(_)))
        {
            return None;
        }
        let index = table.ordered_indexes.iter().find(|def| {
            scans.indexscan
                && def.predicate.is_none()
                && def.expressions.is_none()
                && def.order.is_none()
                && def.columns.as_ref() == [column]
                && matches!(
                    table.columns[column].ty,
                    Type::Int2 | Type::Int4 | Type::Int8
                )
        });
        Some(Self {
            table,
            function,
            column,
            descending: *descending,
            index,
        })
    }

    pub(super) fn execute(
        &self,
        query: &PreparedSelect<'_>,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let context = context.with_relations(context.relations.unwrap_or(&query.relations));
        let offset = page_count(query.offset.as_ref(), "OFFSET", parameters, context)?.unwrap_or(0);
        let count =
            page_count(query.count.as_ref(), "LIMIT", parameters, context)?.unwrap_or(u64::MAX);
        if count == 0 {
            return Ok(());
        }
        let rows = &self.table.rows;
        let mut positions = match self.index {
            Some(index) => index.positions.clone(),
            None => {
                let mut positions = (0..rows.len()).collect::<Vec<_>>();
                positions.sort_by(|&a, &b| {
                    crate::sql::order::compare(&rows[a][self.column], &rows[b][self.column])
                });
                positions
            }
        };
        if self.descending {
            positions.reverse();
        }
        let mut bytes = 0;
        let mut seen = 0u64;
        for pos in positions {
            context.check_timeout()?;
            let input = &rows[pos];
            for targets in self.function.rows(input, parameters, context)? {
                seen += 1;
                if seen > MAX_ROWS as u64 {
                    return Err(limit("projected row limit exceeded"));
                }
                if seen <= offset {
                    continue;
                }
                let mut output = Vec::with_capacity(query.projections.len());
                for expr in &query.projections {
                    let Kind::Column(slot) = expr.kind else {
                        unreachable!()
                    };
                    let value = if slot < input.len() {
                        &input[slot]
                    } else {
                        &targets[slot - input.len()]
                    };
                    bytes = write::budget(bytes, value.bytes())?;
                    output.push(value.clone());
                }
                if !visit(&output)? || seen - offset == count {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

pub(super) fn explain(
    query: &PreparedSelect<'_>,
    context: EvaluationContext,
) -> Result<Option<Output>> {
    use crate::sql::regclass::quote;
    use explain::{detail, node, unsupported};
    let Some(SourcePlan {
        kind: SourceKind::TableFunction(function),
        ..
    }) = query.plans.last()
    else {
        return Ok(None);
    };
    if function.target_widths.is_empty()
        || function.target_widths.contains(&1)
        || function.input_filter.is_some()
        || query.distinct
        || query.filter.is_some()
    {
        return Ok(None);
    }
    let ordered = Ordered::build(query, context.scans);
    if ordered.is_none() && query.plans.len() != 1 {
        return Ok(None);
    }
    let width = ordered.as_ref().map_or(0, |plan| plan.table.columns.len());
    let mut targets = Vec::new();
    let mut start = 0;
    for &size in &function.target_widths {
        let args = function.args[start..start + size]
            .iter()
            .map(|arg| explain::typed_expression(arg, &query.plans, false, context))
            .collect::<Result<Vec<_>>>()?;
        targets.push(format!("generate_series({})", args.join(", ")));
        start += size;
    }
    let mut input = Vec::new();
    let mut outputs = Vec::new();
    let mut wrapped = Vec::new();
    for expr in &query.projections {
        let Kind::Column(slot) = expr.kind else {
            return Err(unsupported());
        };
        if slot < width {
            let column = quote(&query.plans[0].columns[slot].name);
            if !input.contains(&column) {
                input.push(column.clone());
            }
            outputs.push(column.clone());
            wrapped.push(column);
        } else {
            let target = targets.get(slot - width).ok_or_else(unsupported)?;
            outputs.push(target.clone());
            wrapped.push(format!("({target})"));
        }
    }
    if let Some(plan) = &ordered {
        let column = quote(&plan.table.columns[plan.column].name);
        if !input.contains(&column) {
            input.push(column.clone());
            outputs.push(column.clone());
            wrapped.push(column);
        }
    }
    let mut lines = Vec::new();
    let mut depth = 0;
    if query.count.is_some() || query.offset.is_some() {
        node(&mut lines, depth, "Limit");
        detail(&mut lines, depth, "Output", &wrapped.join(", "));
        depth += 1;
    }
    if ordered.is_none() && !query.order.is_empty() {
        let mut keys = Vec::new();
        for (key, desc) in &query.order {
            let Key::Output(i) = key else {
                return Err(unsupported());
            };
            keys.push(format!(
                "{}{}",
                wrapped[*i],
                if *desc { " DESC" } else { "" }
            ));
        }
        node(&mut lines, depth, "Sort");
        detail(&mut lines, depth, "Output", &wrapped.join(", "));
        detail(&mut lines, depth, "Sort Key", &keys.join(", "));
        depth += 1;
    }
    node(&mut lines, depth, "ProjectSet");
    detail(&mut lines, depth, "Output", &outputs.join(", "));
    depth += 1;
    if let Some(plan) = ordered {
        let SourceKind::Table(_, name) = &query.plans[0].kind else {
            unreachable!()
        };
        let table = quote(name);
        if let Some(index) = plan.index {
            let direction = if plan.descending { " Backward" } else { "" };
            node(
                &mut lines,
                depth,
                &format!(
                    "Index Scan{direction} using {} on public.{table}",
                    quote(&index.name)
                ),
            );
            let columns = plan
                .table
                .columns
                .iter()
                .map(|c| quote(&c.name))
                .collect::<Vec<_>>();
            detail(&mut lines, depth, "Output", &columns.join(", "));
        } else {
            node(&mut lines, depth, "Sort");
            detail(&mut lines, depth, "Output", &input.join(", "));
            let column = quote(&plan.table.columns[plan.column].name);
            detail(
                &mut lines,
                depth,
                "Sort Key",
                &format!(
                    "{table}.{column}{}",
                    if plan.descending { " DESC" } else { "" }
                ),
            );
            depth += 1;
            node(&mut lines, depth, &format!("Seq Scan on public.{table}"));
            detail(&mut lines, depth, "Output", &input.join(", "));
        }
    } else {
        node(&mut lines, depth, "Result");
    }
    Ok(Some(explain::output(lines)))
}
