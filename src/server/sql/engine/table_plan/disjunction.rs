use super::*;

// Keep the original list for EXPLAIN while walking each matching
// composite key once in B-tree order.
pub(super) struct Scan<'a> {
    idx: &'a ordered_index::Definition,
    prefix: i64,
    targets: Vec<&'a Bound>,
}

fn eq(expr: &Bound) -> Option<(usize, i64)> {
    let Kind::Binary(op, l, r) = &expr.kind else {
        return None;
    };
    if op != "=" || l.ty != Type::Int4 || r.ty != Type::Int4 {
        return None;
    }
    match (&l.kind, &r.kind) {
        (Kind::Column(i), Kind::Literal(Value::Integer(n)))
        | (Kind::Literal(Value::Integer(n)), Kind::Column(i)) => Some((*i, *n)),
        _ => None,
    }
}
fn gather<'a>(expr: &'a Bound, column: usize, values: &mut Vec<&'a Bound>) -> Option<()> {
    if let Kind::Binary(op, l, r) = &expr.kind
        && op == "or"
    {
        gather(l, column, values)?;
        gather(r, column, values)
    } else {
        let Kind::Binary(op, a, b) = &expr.kind else {
            return None;
        };
        if op != "=" || a.ty != Type::Int4 || b.ty != Type::Int4 {
            return None;
        }
        let target = match (&a.kind, &b.kind) {
            (Kind::Column(i), _) if *i == column => b,
            (_, Kind::Column(i)) if *i == column => a,
            _ => return None,
        };
        if !matches!(
            target.kind,
            Kind::Literal(Value::Integer(_)) | Kind::ScalarSelect(_)
        ) {
            return None;
        }
        values.push(target);
        Some(())
    }
}

impl<'a> Scan<'a> {
    pub(super) fn build(
        table: &'a Table,
        filters: &[&'a Bound],
        query: &PreparedSelect<'_>,
    ) -> Option<Self> {
        if !query.memberships.iter().all(|q| {
            q.plans.is_empty()
                && q.outer_parameters.is_empty()
                && q.memberships.is_empty()
                && q.filter.is_none()
                && q.aggregates.is_empty()
                && q.group_by.is_empty()
                && q.having.is_none()
                && q.union.is_none()
                && q.count.is_none()
                && q.offset.is_none()
                && !q.distinct
                && q.window.is_none()
                && q.order.is_empty()
        }) {
            return None;
        }
        let [a, b] = filters else { return None };
        let (prefix, arms) = if let Some(pair) = eq(a) {
            (pair, b)
        } else {
            (eq(b)?, a)
        };
        table.ordered_indexes.iter().find_map(|idx| {
            if idx.predicate.is_some()
                || idx.expressions.is_some()
                || idx.order.is_some()
                || idx.columns[0] != prefix.0
            {
                return None;
            }
            let mut targets = Vec::new();
            gather(arms, *idx.columns.get(1)?, &mut targets)?;
            (!targets.is_empty()
                && (targets.len() > 1 || idx.include.is_none() && query.memberships.is_empty()))
            .then_some(Self {
                idx,
                prefix: prefix.1,
                targets,
            })
        })
    }
    pub(super) fn scan(
        &self,
        rows: &rows::Rows,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let first = self.idx.columns[0];
        let next = self.idx.columns[1];
        let mut targets = Vec::with_capacity(self.targets.len());
        for arg in &self.targets {
            if let Value::Integer(n) = bind::evaluate(arg, &[], parameters, context)? {
                targets.push(n);
            }
        }
        targets.sort_unstable();
        targets.dedup();
        let entries = self.idx.positions.as_slice();
        let start = entries
            .partition_point(|&pos| scalar(&rows[pos][first]) < Scalar::Integer(self.prefix));
        let end = entries
            .partition_point(|&pos| scalar(&rows[pos][first]) <= Scalar::Integer(self.prefix));
        let mut remaining = &entries[start..end];
        for target in targets {
            let offset = remaining
                .partition_point(|&pos| scalar(&rows[pos][next]) < Scalar::Integer(target));
            remaining = &remaining[offset..];
            while let Some((&pos, rest)) = remaining.split_first() {
                if rows[pos][next] != Value::Integer(target) {
                    break;
                }
                context.check_timeout()?;
                if !visit(&rows[pos])? {
                    return Ok(());
                }
                remaining = rest;
            }
        }
        Ok(())
    }
    pub(super) fn explain(
        &self,
        table: &Table,
        target: &str,
        lines: &mut Vec<String>,
        depth: usize,
    ) {
        let name = quote(&self.idx.name);
        let a = quote(&table.columns[self.idx.columns[0]].name);
        let b = quote(&table.columns[self.idx.columns[1]].name);
        let mut plans = 0;
        let values = self
            .targets
            .iter()
            .map(|arg| match arg.kind {
                Kind::Literal(Value::Integer(n)) => n.to_string(),
                Kind::ScalarSelect(_) => {
                    plans += 1;
                    format!("(InitPlan {plans}).col1")
                }
                _ => unreachable!("validated array argument"),
            })
            .collect::<Vec<_>>();
        let array = if values.len() == 1 {
            values[0].clone()
        } else if plans == 0 {
            format!("'{{{}}}'::integer[]", values.join(","))
        } else {
            format!("ARRAY[{}]", values.join(", "))
        };
        let probe = if values.len() == 1 {
            array
        } else {
            format!("ANY ({array})")
        };
        explain::node(
            lines,
            depth,
            &format!("Index Scan using {name} on {target}"),
        );
        explain::detail(
            lines,
            depth,
            "Index Cond",
            &format!("(({a} = {}) AND ({b} = {probe}))", self.prefix),
        );
        for n in 1..=plans {
            lines.push(format!("{}InitPlan {n}", " ".repeat(depth * 6 + 2)));
            lines.push(format!("{}->  Result", " ".repeat(depth * 6 + 4)));
        }
    }
}
