use super::*;

// Keep the original list for EXPLAIN while walking each matching
// composite key once in B-tree order.
pub(super) struct Scan<'a> {
    idx: &'a ordered_index::Definition,
    prefix: i64,
    targets: Vec<i64>,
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
fn gather(expr: &Bound, column: usize, values: &mut Vec<i64>) -> Option<()> {
    if let Kind::Binary(op, l, r) = &expr.kind
        && op == "or"
    {
        gather(l, column, values)?;
        gather(r, column, values)
    } else {
        let (i, n) = eq(expr)?;
        if i != column {
            return None;
        }
        values.push(n);
        Some(())
    }
}

impl<'a> Scan<'a> {
    pub(super) fn build(table: &'a Table, filters: &[&Bound]) -> Option<Self> {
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
            (targets.len() > 1).then_some(Self {
                idx,
                prefix: prefix.1,
                targets,
            })
        })
    }
    pub(super) fn scan(
        &self,
        rows: &rows::Rows,
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let first = self.idx.columns[0];
        let next = self.idx.columns[1];
        let mut targets = self.targets.clone();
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
        let values = self
            .targets
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        explain::node(
            lines,
            depth,
            &format!("Index Scan using {name} on {target}"),
        );
        explain::detail(
            lines,
            depth,
            "Index Cond",
            &format!(
                "(({a} = {}) AND ({b} = ANY ('{{{values}}}'::integer[])))",
                self.prefix
            ),
        );
    }
}
