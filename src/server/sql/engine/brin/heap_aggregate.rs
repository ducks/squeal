use super::*;
use crate::sql::{regclass::quote, settings::ScanSettings};

pub(in crate::sql::engine) struct HeapAggregate<'a> {
    table: &'a Table,
    name: &'a str,
    filter: &'a Bound,
    probe: Option<Probe<'a>>,
}

impl<'a> HeapAggregate<'a> {
    pub(in crate::sql::engine) fn build(
        query: &'a PreparedSelect<'_>,
        scans: ScanSettings,
    ) -> Option<Self> {
        let [
            SourcePlan {
                kind: SourceKind::Heap(table, name, None),
                columns,
                ..
            },
        ] = query.plans.as_slice()
        else {
            return None;
        };
        if query.aggregates.is_empty()
            || !query.group_by.is_empty()
            || query.having.is_some()
            || !query.order.is_empty()
            || query.distinct
            || query.window.is_some()
            || query.union.is_some()
            || query.count.is_some()
            || query.offset.is_some()
            || columns.len() != table.columns.len() + 1
        {
            return None;
        }
        let filter = query.filter.as_ref()?;
        let probe = if scans.bitmapscan {
            Probe::resolve(table, filter, scans.seqscan)
        } else {
            None
        };
        Some(Self {
            table,
            name,
            filter,
            probe,
        })
    }

    pub(in crate::sql::engine) fn scan(
        &self,
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let layout = self.table.layout();
        let mut entries: Vec<_> = layout.live.iter().copied().enumerate().collect();
        entries.sort_unstable_by_key(|entry| entry.1);
        for (slot, (block, offset)) in entries {
            context.check_timeout()?;
            if let Some(probe) = &self.probe {
                let group = Some(probe.index.group(block));
                let pos = probe
                    .index
                    .ranges
                    .binary_search_by_key(&group, |s| s.group)
                    .map_err(|_| limit("missing BRIN summary"))?;
                if !probe.candidates[pos] {
                    continue;
                }
            }
            let mut row = self.table.rows[slot].clone();
            row.push(Value::Tid(block, offset));
            // The grouping visitor rechecks the full predicate against each tuple.
            if !visit(&row)? {
                break;
            }
        }
        Ok(())
    }

    pub(in crate::sql::engine) fn explain(
        &self,
        query: &PreparedSelect<'_>,
        context: EvaluationContext,
        costs: bool,
    ) -> Result<Output> {
        let condition = explain::typed_expression(self.filter, &query.plans, false, context)?;
        let mut target = quote(self.name);
        if let Some(alias) = query.plans[0]
            .columns
            .first()
            .and_then(|c| c.qualifier.as_deref())
            .filter(|a| *a != self.name)
        {
            target.push(' ');
            target.push_str(&quote(alias));
        }
        // Estimate candidate pages from the observed fraction of matching
        // ranges. Charge one sequential page read, tuple CPU and predicate CPU.
        let pages = self.table.layout().allocated() / 8192;
        let (startup, fraction) = self.probe.as_ref().map_or((0., 1.), |p| {
            let ranges = p.candidates.len();
            let hits = p.candidates.iter().filter(|&&x| x).count();
            (
                p.index.bytes().div_ceil(8192) as f64 + ranges as f64 * 0.0025,
                hits as f64 / ranges.max(1) as f64,
            )
        });
        let rows = (self.table.rows.len() as f64 * fraction).ceil() as usize;
        let total = startup + (pages as f64 * fraction).ceil() + rows as f64 * 0.0125;
        let reduction = total + rows as f64 * query.aggregates.len() as f64 * 0.0025;
        let width: usize = query
            .projections
            .iter()
            .map(|expr| {
                let size = crate::sql::base::column_size(expr.ty);
                if size > 0 { size as usize } else { 32 }
            })
            .sum();
        let mut lines = Vec::new();
        let cost = |from: f64, to: f64, n: usize, w: usize| {
            if costs {
                format!("  (cost={from:.2}..{to:.2} rows={n} width={w})")
            } else {
                String::new()
            }
        };
        explain::node(
            &mut lines,
            0,
            &format!("Aggregate{}", cost(reduction, reduction + 0.01, 1, width)),
        );
        let scan = cost(startup, total, rows, 6);
        if let Some(probe) = &self.probe {
            explain::node(
                &mut lines,
                1,
                &format!("Bitmap Heap Scan on {target}{scan}"),
            );
            explain::detail(&mut lines, 1, "Recheck Cond", &condition);
            explain::node(
                &mut lines,
                2,
                &format!(
                    "Bitmap Index Scan on {}{}",
                    quote(&probe.index.name),
                    cost(0., startup, rows, 0)
                ),
            );
            explain::detail(&mut lines, 2, "Index Cond", &condition);
        } else {
            explain::node(&mut lines, 1, &format!("Seq Scan on {target}{scan}"));
            explain::detail(&mut lines, 1, "Filter", &condition);
        }
        Ok(explain::output(lines))
    }
}
