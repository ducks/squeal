//! Group contiguous integer keys using the index key directory.
use super::*;
use crate::sql::{order::Key, settings::ScanSettings};

pub(super) struct Plan<'a> {
    index: &'a ordered_index::Definition,

    width: usize,
    group: usize,
    argument: usize,
}

impl<'a> Plan<'a> {
    pub(super) fn build(query: &'a PreparedSelect<'_>, scans: ScanSettings) -> Option<Self> {
        let [
            SourcePlan {
                kind: SourceKind::Table(table, _),
                ..
            },
        ] = query.plans.as_slice()
        else {
            return None;
        };
        let [group] = query.group_by.as_slice() else {
            return None;
        };
        let Kind::Column(group) = group.kind else {
            return None;
        };
        let [aggregate] = query.aggregates.as_slice() else {
            return None;
        };
        let argument = aggregate.integer_sum()?;
        let [(sort, false)] = query.order.as_slice() else {
            return None;
        };
        let sort = match sort {
            Key::Expression(expr) => expr,
            Key::Output(i) => &query.projections[*i],
        };
        if !scans.indexscan
            || !scans.indexonlyscan
            || query.count.is_none()
            || query.filter.is_some()
            || query.having.is_some()
            || query.distinct
            || query.window.is_some()
            || !matches!(sort.kind,Kind::Column(i) if i==group)
        {
            return None;
        }
        let width = table.columns.len();
        let mut used = BTreeSet::new();
        for expr in &query.projections {
            view_projection::columns_outside(expr, &[], &mut used);
        }
        if used.iter().any(|&i| i != group && i != width) {
            return None;
        }
        let index = table
            .ordered_indexes
            .iter()
            .find(|i| i.columns.as_ref() == [group, argument] && i.pairs().is_some())?;
        Some(Self {
            index,
            width,
            group,
            argument,
        })
    }

    pub(super) fn execute(
        &self,
        query: &PreparedSelect<'_>,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let integer =
            |value: Option<i32>| value.map_or(Value::Null, |n| Value::Integer(i64::from(n)));
        let mut row = vec![Value::Null; self.width];
        for group in self
            .index
            .pairs()
            .expect("covering pair index")
            .chunk_by(|a, b| a.0 == b.0)
        {
            row.truncate(self.width);
            row[self.group] = integer(group[0].0);
            let mut totals = aggregate::State::default();
            for &(_, value) in group {
                context.check_timeout()?;
                row[self.argument] = integer(value);
                totals.accumulate(&query.aggregates, &row, parameters, context)?;
            }
            totals.append(&query.aggregates, &mut row)?;
            if !visit(&row)? {
                break;
            }
        }
        Ok(())
    }
}
