use super::*;
use crate::sql::regclass::quote;

pub(super) struct Plan<'a> {
    expr: &'a Bound,
    argument: i64,
    table: &'a Table,
    name: &'a str,
    routine: &'a str,
    workers: usize,
    index: Option<&'a ordered_index::Definition>,
}

impl<'a> Plan<'a> {
    pub(super) fn build(
        query: &'a PreparedSelect<'_>,
        context: EvaluationContext<'a>,
    ) -> Option<Self> {
        if !query.distinct
            || query.distinct_on.is_some()
            || query.filter.is_some()
            || query.having.is_some()
            || !query.group_by.is_empty()
            || !query.aggregates.is_empty()
            || !query.order.is_empty()
            || query.window.is_some()
            || query.union.is_some()
            || query.offset.is_some()
            || query.count.is_some()
            || !query.memberships.is_empty()
        {
            return None;
        }
        let [source] = query.plans.as_slice() else {
            return None;
        };
        let SourceKind::Table(table, name) = &source.kind else {
            return None;
        };
        let [expr] = query.projections.as_slice() else {
            return None;
        };
        let Kind::SqlCall(call, args) = &expr.kind else {
            return None;
        };
        let [arg] = args.as_slice() else { return None };
        let Kind::Literal(Value::Integer(argument)) = arg.kind else {
            return None;
        };
        if expr.ty != Type::Int4 || arg.ty != Type::Int4 || table.rows.len() > MAX_ROWS {
            return None;
        }
        let definition = query
            .lookup_catalog?
            .routine_registry()
            .definitions
            .get(&call.oid)?;
        let sql = definition.sql.as_ref()?;
        if !sql.plpgsql || sql.setof || sql.procedure {
            return None;
        }
        let scans = context.scans;
        let workers = if sql.parallel == b's' {
            parallel_group::worker_count(table, scans, table.rows.len()).unwrap_or(0)
        } else {
            0
        };
        let index = if workers == 0 && scans.indexscan && scans.indexonlyscan {
            table
                .ordered_indexes
                .iter()
                .filter(|i| i.predicate.is_none() && i.expressions.is_none())
                .min_by_key(|i| (i.columns.len(), i.name.as_ref()))
        } else {
            None
        };
        Some(Self {
            expr,
            argument,
            table,
            name,
            routine: &definition.name,
            workers,
            index,
        })
    }

    pub(super) fn explain(&self) -> Output {
        use explain::{detail, node};
        let mut lines = Vec::new();
        let mut depth = 0;
        node(&mut lines, depth, "Unique");
        if self.workers > 0 {
            node(&mut lines, 1, "Gather Merge");
            detail(&mut lines, 1, "Workers Planned", &self.workers.to_string());
            node(&mut lines, 2, "Unique");
            depth = 2;
        }
        node(&mut lines, depth + 1, "Sort");
        detail(
            &mut lines,
            depth + 1,
            "Sort Key",
            &format!("({}({}))", quote(self.routine), self.argument),
        );
        let access = if let Some(index) = self.index {
            format!("Index Only Scan using {}", quote(&index.name))
        } else if self.workers > 0 {
            "Parallel Seq Scan".into()
        } else {
            "Seq Scan".into()
        };
        node(
            &mut lines,
            depth + 2,
            &format!("{access} on {}", quote(self.name)),
        );
        explain::output(lines)
    }

    pub(super) fn scan(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Vec<materialized_select::Row>> {
        // Even a constant argument can invoke a volatile routine. Evaluate
        // once per input and only deduplicate the resulting values.
        let run = |size: usize| -> Result<Vec<Value>> {
            let mut values = Vec::with_capacity(size);
            for _ in 0..size {
                context.check_timeout()?;
                values.push(bind::evaluate(self.expr, &[], parameters, context)?);
            }
            values.sort_unstable();
            values.dedup();
            Ok(values)
        };
        let values = if self.workers == 0 {
            run(self
                .index
                .map_or(self.table.rows.len(), |i| i.positions.len()))?
        } else {
            std::thread::scope(|scope| -> Result<_> {
                let mut handles = Vec::new();
                for rows in self
                    .table
                    .rows
                    .chunks(self.table.rows.len().div_ceil(self.workers))
                {
                    handles.push(
                        std::thread::Builder::new()
                            .stack_size(8 * 1024 * 1024)
                            .spawn_scoped(scope, move || run(rows.len()))
                            .map_err(|_| limit("could not start parallel worker"))?,
                    );
                }
                let mut merged = std::collections::BTreeSet::new();
                for handle in handles {
                    merged.extend(
                        handle
                            .join()
                            .map_err(|_| limit("parallel worker failed"))??,
                    );
                }
                Ok(merged.into_iter().collect())
            })?
        };
        Ok(values
            .into_iter()
            .map(|value| (vec![value], vec![], None))
            .collect())
    }
}
