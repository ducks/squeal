use super::*;

pub(super) struct Scan<'a> {
    index: &'a index::Definition,
    fixed: Option<bool>,
    pub(super) backward: bool,
}

fn test(expr: &Bound, column: usize) -> Option<bool> {
    let is_key = |term: &Bound| matches!(term.kind,Kind::Column(i) if i==column);
    match &expr.kind {
        _ if is_key(expr) => Some(true),
        Kind::Not(arg) if is_key(arg) => Some(false),
        Kind::Is(arg, Some(truth), false) if is_key(arg) => Some(*truth),
        Kind::Binary(op, a, b) if op == "=" => {
            let literal = if is_key(a) {
                b
            } else if is_key(b) {
                a
            } else {
                return None;
            };
            if let Kind::Literal(Value::Bool(truth)) = literal.kind {
                Some(truth)
            } else {
                None
            }
        }
        _ => None,
    }
}

impl<'a> Scan<'a> {
    pub(super) fn build(query: &PreparedSelect<'_>, table: &'a Table) -> Option<Self> {
        if query.distinct
            || query.window.is_some()
            || !query.aggregates.is_empty()
            || query.order.is_empty()
        {
            return None;
        }
        let backward = query.order[0].1;
        table.unique_indexes.iter().find_map(|index| {
            let &[first, second] = index.columns.as_slice() else {
                return None;
            };
            if index.invalid
                || index.order.is_some()
                || !index.matches_key(&index.columns)
                || table.columns[first].ty != Type::Bool
                || !matches!(
                    table.columns[second].ty,
                    Type::Int2 | Type::Int4 | Type::Int8
                )
            {
                return None;
            }
            let fixed = match &query.filter {
                Some(expr) => Some(test(expr, first)?),
                None => None,
            };
            let required = &index.columns[usize::from(fixed.is_some())..];
            if query.order.len() != required.len()
                || !query
                    .order
                    .iter()
                    .zip(required)
                    .all(|((key, desc), &slot)| {
                        let expr = match key {
                            Key::Expression(expr) => expr,
                            Key::Output(i) => &query.projections[*i],
                        };
                        *desc == backward && matches!(expr.kind,Kind::Column(i) if i==slot)
                    })
            {
                return None;
            }
            Some(Self {
                index,
                fixed,
                backward,
            })
        })
    }
    pub(super) fn scan(
        &self,
        table: &Table,
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let entries = table.rows.unique_key_positions(&self.index.columns);
        let mut selected = if let Some(value) = self.fixed {
            let cmp = |&pos: &usize| {
                crate::sql::order::compare(
                    &table.rows[pos][self.index.columns[0]],
                    &Value::Bool(value),
                )
            };
            entries.partition_point(|p| cmp(p).is_lt())..entries.partition_point(|p| cmp(p).is_le())
        } else {
            0..entries.len()
        };
        while let Some(i) = if self.backward {
            selected.next_back()
        } else {
            selected.next()
        } {
            context.check_timeout()?;
            if !visit(&table.rows[entries[i]])? {
                break;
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
        let direction = if self.backward { " Backward" } else { "" };
        explain::node(
            lines,
            depth,
            &format!(
                "Index Scan{direction} using {} on {target}",
                quote(&self.index.name)
            ),
        );
        if let Some(value) = self.fixed {
            let key = quote(&table.columns[self.index.columns[0]].name);
            explain::detail(lines, depth, "Index Cond", &format!("({key} = {value})"));
        }
    }
}
