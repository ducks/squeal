use super::*;
use crate::sql::regclass::quote;

pub(super) struct Plan<'a> {
    table: &'a Table,
    name: &'a str,
    keys: Vec<usize>,
    output: Vec<usize>,
}

fn simple(query: &PreparedSelect<'_>) -> bool {
    query.filter.is_none()
        && query.group_by.is_empty()
        && query.having.is_none()
        && query.order.is_empty()
        && query.window.is_none()
        && query.union.is_none()
        && query.offset.is_none()
        && query.count.is_none()
        && query.distinct_on.is_none()
        && query.memberships.is_empty()
}

impl<'a> Plan<'a> {
    pub(super) fn build(query: &'a PreparedSelect<'_>, hash: bool) -> Option<Self> {
        let [outer] = query.plans.as_slice() else {
            return None;
        };
        let SourceKind::Derived(inner, false) = &outer.kind else {
            return None;
        };
        let [agg] = query.aggregates.as_slice() else {
            return None;
        };
        let [projection] = query.projections.as_slice() else {
            return None;
        };
        if !hash
            || query.distinct
            || !agg.counts_rows()
            || !simple(query)
            || !simple(inner)
            || !matches!(projection.kind,Kind::Column(slot) if slot==outer.columns.len())
            || !inner.distinct
            || !inner.aggregates.is_empty()
        {
            return None;
        }
        let [source] = inner.plans.as_slice() else {
            return None;
        };
        let SourceKind::Table(table, name) = &source.kind else {
            return None;
        };
        if !table.defaults.is_empty() || table.rows.len() > MAX_ROWS {
            return None;
        }
        let mut keys = Vec::new();
        let mut output = Vec::new();
        for expr in &inner.projections {
            let Kind::Column(i) = expr.kind else {
                return None;
            };
            if !matches!(expr.ty, Type::Int2 | Type::Int4 | Type::Int8)
                || table.columns.get(i)?.ty != expr.ty
            {
                return None;
            }
            output.push(i);
            if !keys.contains(&i) {
                keys.push(i);
            }
        }
        if keys.is_empty() || keys.len() > 8 {
            return None;
        }
        Some(Self {
            table,
            name,
            keys,
            output,
        })
    }

    pub(super) fn scan(
        &self,
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for row in self.table.rows.iter() {
            context.check_timeout()?;
            let mut key = Vec::with_capacity(self.keys.len());
            for &slot in &self.keys {
                key.push(match row[slot] {
                    Value::Integer(n) => Some(n),
                    Value::Null => None,
                    _ => return Err(limit("invalid integer DISTINCT input")),
                });
            }
            seen.insert(key);
        }
        let mut row = vec![Value::Null; self.output.len()];
        row.push(Value::Integer(seen.len() as i64));
        visit(&row)?;
        Ok(())
    }

    pub(super) fn explain(&self) -> Output {
        use explain::{detail, node};
        let relation = quote(self.name);
        let columns = |slots: &[usize]| {
            slots
                .iter()
                .map(|&i| format!("{relation}.{}", quote(&self.table.columns[i].name)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let projected = columns(&self.output);
        let mut lines = vec![];
        node(&mut lines, 0, "Aggregate");
        detail(&mut lines, 0, "Output", "count(*)");
        node(&mut lines, 1, "HashAggregate");
        detail(&mut lines, 1, "Output", &projected);
        detail(&mut lines, 1, "Group Key", &columns(&self.keys));
        node(&mut lines, 2, &format!("Seq Scan on public.{relation}"));
        detail(&mut lines, 2, "Output", &projected);
        explain::output(lines)
    }
}
