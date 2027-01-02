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
            || query.cube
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

impl Plan<'_> {
    fn expression(
        &self,
        expr: &Bound,
        query: &PreparedSelect<'_>,
        context: EvaluationContext,
    ) -> Result<String> {
        let render = |e| self.expression(e, query, context);
        match &expr.kind {
            Kind::Column(i) if *i == self.width => Ok(format!(
                "sum({})",
                crate::sql::regclass::quote(&query.plans[0].columns[self.argument].name)
            )),
            Kind::Binary(op, a, b) => Ok(format!("({} {op} {})", render(a)?, render(b)?)),
            Kind::Cast(inner, _) if !matches!(inner.kind, Kind::Literal(_)) => {
                Ok(format!("({})::{}", render(inner)?, expr.ty.display_name()))
            }
            _ => explain::typed_expression(expr, &query.plans, false, context),
        }
    }
    pub(super) fn explain(
        &self,
        query: &PreparedSelect<'_>,
        context: EvaluationContext,
    ) -> Result<Output> {
        use crate::sql::regclass::quote;
        use explain::{detail, node};
        let SourceKind::Table(_, name) = &query.plans[0].kind else {
            unreachable!()
        };
        let relation = quote(name);
        let group = quote(&query.plans[0].columns[self.group].name);
        let arg = quote(&query.plans[0].columns[self.argument].name);
        let mut outputs = Vec::new();
        let mut parent = Vec::new();
        for expr in &query.projections {
            let value = self.expression(expr, query, context)?;
            parent.push(if matches!(expr.kind,Kind::Column(i) if i==self.group) {
                value.clone()
            } else {
                format!("({value})")
            });
            outputs.push(value);
        }
        if !outputs.contains(&group) {
            outputs.push(group.clone());
            parent.push(group.clone());
        }
        let mut lines = Vec::new();
        node(&mut lines, 0, "Limit");
        detail(&mut lines, 0, "Output", &parent.join(", "));
        node(&mut lines, 1, "GroupAggregate");
        detail(&mut lines, 1, "Output", &outputs.join(", "));
        detail(&mut lines, 1, "Group Key", &format!("{relation}.{group}"));
        node(
            &mut lines,
            2,
            &format!(
                "Index Only Scan using {} on public.{relation}",
                quote(&self.index.name)
            ),
        );
        detail(&mut lines, 2, "Output", &format!("{group}, {arg}"));
        Ok(explain::output(lines))
    }
}
