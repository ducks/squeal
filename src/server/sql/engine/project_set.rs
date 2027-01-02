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
