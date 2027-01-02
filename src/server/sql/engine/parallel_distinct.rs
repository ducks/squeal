use super::*;
use crate::sql::{regclass::quote, settings::ScanSettings};

pub(super) struct Plan<'a> {
    table: &'a Table,
    name: &'a str,
    column: usize,
    workers: usize,
    fixed: Option<i64>,
}

impl<'a> Plan<'a> {
    pub(super) fn build(query: &'a PreparedSelect<'_>, scans: ScanSettings) -> Option<Self> {
        if !query.distinct
            || query.distinct_on.is_some()
            || !scans.hashagg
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
        let Kind::Column(column) = expr.kind else {
            return None;
        };
        if !table.defaults.is_empty()
            || !matches!(expr.ty, Type::Int2 | Type::Int4 | Type::Int8)
            || table.columns.get(column)?.ty != expr.ty
        {
            return None;
        }
        let fixed = if let Some(filter) = &query.filter {
            // A single equality has no residual predicate or volatile call.
            let Kind::Binary(op, _, rhs) = &filter.kind else {
                return None;
            };
            if op != "=" || !table_plan::single_value(query) {
                return None;
            }
            let Kind::Literal(Value::Integer(value)) = rhs.kind else {
                return None;
            };
            // With a one-row limit, frequent keys are cheaper to find in
            // a serial scan. Use a bounded sample until the catalog keeps
            // per-column frequencies for analyzed relations.
            if table.estimated_rows.is_some() {
                let sample = table.rows.len().min(128);
                let hits = (0..sample)
                    .filter(|&i| table.rows[i][column] == Value::Integer(value))
                    .count();
                if hits > 1 {
                    return None;
                }
            }
            Some(value)
        } else {
            None
        };
        let gathered = if fixed.is_some() {
            usize::from(scans.gather_workers)
        } else {
            table.rows.len()
        };
        let workers = parallel_group::worker_count(table, scans, gathered)?;
        Some(Self {
            table,
            name,
            column,
            workers,
            fixed,
        })
    }

    pub(super) fn explain(&self) -> Output {
        let key = quote(&self.table.columns[self.column].name);
        let mut lines = Vec::new();
        use explain::{detail, node};
        if let Some(value) = self.fixed {
            node(&mut lines, 0, "Limit");
            node(&mut lines, 1, "Gather");
            detail(&mut lines, 1, "Workers Planned", &self.workers.to_string());
            node(&mut lines, 2, "Limit");
            node(
                &mut lines,
                3,
                &format!("Parallel Seq Scan on {}", quote(self.name)),
            );
            detail(&mut lines, 3, "Filter", &format!("({key} = {value})"));
            return explain::output(lines);
        }
        node(&mut lines, 0, "Unique");
        node(&mut lines, 1, "Gather Merge");
        detail(&mut lines, 1, "Workers Planned", &self.workers.to_string());
        node(&mut lines, 2, "Sort");
        detail(&mut lines, 2, "Sort Key", &key);
        node(&mut lines, 3, "HashAggregate");
        detail(&mut lines, 3, "Group Key", &key);
        node(
            &mut lines,
            4,
            &format!("Parallel Seq Scan on {}", quote(self.name)),
        );
        explain::output(lines)
    }

    pub(super) fn scan(
        &self,
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        // Keep one representative row per worker key. NULL sorts after all
        // integers and is one group, including across worker boundaries.
        let column = self.column;
        let size = self.table.rows.len().div_ceil(self.workers);
        if let Some(value) = self.fixed {
            use std::sync::atomic::{AtomicBool, Ordering};
            let done = AtomicBool::new(false);
            let found = std::thread::scope(|scope| -> Result<_> {
                let mut handles = Vec::new();
                for chunk in self.table.rows.chunks(size) {
                    let done = &done;
                    handles.push(
                        std::thread::Builder::new()
                            .spawn_scoped(scope, move || -> Result<_> {
                                for row in chunk {
                                    if done.load(Ordering::Relaxed) {
                                        break;
                                    }
                                    context.check_timeout()?;
                                    if row[column] == Value::Integer(value)
                                        && !done.swap(true, Ordering::Relaxed)
                                    {
                                        return Ok(Some(row));
                                    }
                                }
                                Ok(None)
                            })
                            .map_err(|_| limit("could not start parallel worker"))?,
                    );
                }
                let mut result = None;
                for h in handles {
                    result = result.or(h.join().map_err(|_| limit("parallel worker failed"))??);
                }
                Ok(result)
            })?;
            if let Some(row) = found {
                visit(row)?;
            }
            return Ok(());
        }
        let mut runs = std::thread::scope(|scope| -> Result<Vec<_>> {
            let mut handles = Vec::new();
            for chunk in self.table.rows.chunks(size) {
                handles.push(
                    std::thread::Builder::new()
                        .spawn_scoped(scope, move || -> Result<_> {
                            let mut groups = std::collections::HashMap::new();
                            for row in chunk {
                                context.check_timeout()?;
                                let key = match row[column] {
                                    Value::Integer(n) => (false, n),
                                    Value::Null => (true, 0),
                                    _ => return Err(limit("invalid integer DISTINCT key")),
                                };
                                groups.entry(key).or_insert(row);
                            }
                            let mut run: Vec<_> = groups.into_iter().collect();
                            run.sort_unstable_by_key(|(key, _)| *key);
                            Ok(run.into_iter().peekable())
                        })
                        .map_err(|_| limit("could not start parallel worker"))?,
                );
            }
            handles
                .into_iter()
                .map(|h| h.join().map_err(|_| limit("parallel worker failed"))?)
                .collect()
        })?;
        // At most eight sorted streams. Advance every stream with the
        // minimum key before emitting a representative.
        while let Some(key) = runs.iter_mut().filter_map(|r| r.peek().map(|p| p.0)).min() {
            context.check_timeout()?;
            let mut emitted = false;
            for run in &mut runs {
                if let Some((_, row)) = run.next_if(|p| p.0 == key)
                    && !emitted
                {
                    if !visit(row)? {
                        return Ok(());
                    }
                    emitted = true;
                }
            }
        }
        Ok(())
    }
}
