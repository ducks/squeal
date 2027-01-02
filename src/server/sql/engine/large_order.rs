use super::*;
use crate::sql::order::{self, Key};

// A direct projection needs only row positions during sorting. Maintain
// the lower product limit for joins and bound retained data by bytes.
pub(super) struct Scan<'a> {
    table: &'a Table,
    ordered: Option<&'a table_plan::Plan<'a>>,
    keys: Vec<(usize, bool, bool)>,
    heap: bool,
}

impl<'a> Scan<'a> {
    pub(super) fn build(
        q: &PreparedSelect<'a>,
        plan: Option<&'a table_plan::Plan<'a>>,
    ) -> Option<Self> {
        let [source] = q.plans.as_slice() else {
            return None;
        };
        let (table, heap) = match &source.kind {
            SourceKind::Table(t, _) => (*t, false),
            SourceKind::Heap(t, _, None) if q.filter.is_none() => (*t, true),
            _ => return None,
        };
        if table.rows.len() <= MAX_ROWS
            || q.order.is_empty() && (q.filter.is_none() || q.count.is_some() || q.offset.is_some())
            || q.distinct
            || q.distinct_on.is_some()
            || q.window.is_some()
            || !q.group_by.is_empty()
            || !q.aggregates.is_empty()
            || q.having.is_some()
            || !q.memberships.is_empty()
            || q.with_ties
            || !q
                .projections
                .iter()
                .all(|p| matches!(p.kind,Kind::Column(i) if i<table.columns.len()))
        {
            return None;
        }
        let mut keys = Vec::new();
        for (key, desc) in &q.order {
            let expr = match key {
                Key::Expression(e) => e,
                Key::Output(i) => &q.projections[*i],
            };
            let (arg, null) = match &expr.kind {
                Kind::Is(a, None, false) => (a.as_ref(), true),
                _ => (expr, false),
            };
            let Kind::Column(i) = arg.kind else {
                return None;
            };
            if i >= table.columns.len() && (!heap || i != table.columns.len()) {
                return None;
            }
            keys.push((i, *desc, null));
        }
        Some(Self {
            table,
            heap,
            keys,
            ordered: plan.filter(|p| p.ordered()),
        })
    }

    pub(super) fn execute(
        &self,
        q: &PreparedSelect<'_>,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let rows = &self.table.rows;
        if rows.len() > MAX_TABLE_ROWS || rows.bytes() > MAX_BYTES {
            return Err(limit("large scan input limit exceeded"));
        }
        let context = context.with_relations(context.relations.unwrap_or(&q.relations));
        let mut skip = page_count(q.offset.as_ref(), "OFFSET", parameters, context)?.unwrap_or(0);
        let mut take =
            page_count(q.count.as_ref(), "LIMIT", parameters, context)?.unwrap_or(u64::MAX);
        if take == 0 {
            return Ok(());
        }
        let mut bytes = q.relations.bytes();
        let mut emit = |row: &[Value]| {
            context.check_timeout()?;
            if skip > 0 {
                skip -= 1;
                return Ok(true);
            }
            let mut projected = Vec::with_capacity(q.projections.len());
            for expr in &q.projections {
                let Kind::Column(i) = expr.kind else {
                    unreachable!()
                };
                bytes = write::budget(bytes, row[i].bytes().max(std::mem::size_of::<Value>()))?;
                projected.push(row[i].clone());
            }
            take -= 1;
            Ok(visit(&projected)? && take > 0)
        };
        if let Some(plan) = self.ordered {
            return plan.scan_input(parameters, context, &mut emit);
        }
        let mut positions = Vec::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            context.check_timeout()?;
            if let Some(filter) = &q.filter
                && bind::evaluate(filter, row, parameters, context)? != Value::Bool(true)
            {
                continue;
            }
            positions.push(i)
        }
        let layout = self.heap.then(|| self.table.layout());
        order::sort(&mut positions, &q.order, &q.projections, |&a, &b| {
            for &(i, desc, null) in &self.keys {
                let cmp = if i == self.table.columns.len() {
                    let tids = &layout.as_ref().expect("heap scan").live;
                    tids[a].cmp(&tids[b])
                } else if null {
                    (rows[a][i] == Value::Null).cmp(&(rows[b][i] == Value::Null))
                } else {
                    order::compare(&rows[a][i], &rows[b][i])
                };
                if !cmp.is_eq() {
                    return if desc { cmp.reverse() } else { cmp };
                }
            }
            std::cmp::Ordering::Equal
        });
        for i in positions {
            if !emit(&rows[i])? {
                break;
            }
        }
        Ok(())
    }
}
