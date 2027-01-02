use super::*;

pub(super) struct Scan<'a> {
    index: &'a ordered_index::Definition,
    target: Option<&'a Bound>,
    filter: &'a Bound,
    subplan: Option<Box<Self>>,
}

fn parameter_expression(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Parameter(_) => true,
        Kind::Binary(op, l, r) if matches!(op.as_str(), "+" | "-") => {
            parameter_expression(l) && matches!(r.kind, Kind::Literal(Value::Integer(_)))
        }
        _ => false,
    }
}

fn outer_filter(expr: &Bound, keys: &[usize]) -> bool {
    match &expr.kind {
        Kind::Binary(op, a, b)
            if matches!(
                op.as_str(),
                "and" | "or" | "=" | "<" | ">" | "<=" | ">=" | "<>" | "!="
            ) =>
        {
            outer_filter(a, keys) && outer_filter(b, keys)
        }
        Kind::Column(i) => keys.contains(i),
        Kind::ScalarSelect(0) | Kind::Literal(Value::Integer(_)) => true,
        _ => false,
    }
}

impl<'a> Scan<'a> {
    pub(super) fn build(query: &'a PreparedSelect<'_>, count: bool) -> Option<Self> {
        if query.distinct
            || query.window.is_some()
            || !query.order.is_empty()
            || query.offset.is_some()
            || query.union.is_some()
            || query.having.is_some()
            || !query.group_by.is_empty()
        {
            return None;
        }
        let [
            SourcePlan {
                kind: SourceKind::Table(table, _),
                ..
            },
        ] = query.plans.as_slice()
        else {
            return None;
        };
        let filter = query.filter.as_ref()?;
        let indexes = table.ordered_indexes.iter().filter(|idx| {
            idx.order.is_none()
                && idx.predicate.is_none()
                && idx.expressions.is_none()
                && idx
                    .columns
                    .iter()
                    .all(|&i| table.columns[i].ty == Type::Int4)
        });
        if count {
            let [inner] = query.memberships.as_slice() else {
                return None;
            };
            let subplan = Self::build(inner, false)?;
            let index = indexes
                .filter(|idx| {
                    outer_filter(filter, &idx.columns)
                        && inner
                            .outer_parameters
                            .iter()
                            .all(|(i, _)| idx.columns.contains(i))
                })
                .min_by_key(|idx| idx.columns.len())?;
            Some(Self {
                index,
                target: None,
                filter,
                subplan: Some(Box::new(subplan)),
            })
        } else {
            if query.outer_parameters.is_empty()
                || !query.memberships.is_empty()
                || !query.aggregates.is_empty()
            {
                return None;
            }
            let Kind::Binary(op, key, arg) = &filter.kind else {
                return None;
            };
            let Kind::Column(slot) = key.kind else {
                return None;
            };
            if op != "=" || arg.ty != Type::Int4 || !parameter_expression(arg) {
                return None;
            }
            let index = indexes
                .filter(|idx| {
                    idx.columns[0] == slot
                        && query
                            .projections
                            .iter()
                            .all(|p| matches!(p.kind,Kind::Column(i) if idx.columns.contains(&i)))
                })
                .min_by_key(|idx| idx.columns.len())?;
            Some(Self {
                index,
                target: Some(arg),
                filter,
                subplan: None,
            })
        }
    }

    pub(super) fn scan(
        &self,
        table: &Table,
        params: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let width = self.index.columns.len();
        let keys = table.rows.integer_keys(self.index);
        let mut start = 0;
        let mut end = keys.len() / width;
        if let Some(target) = self.target {
            let Value::Integer(n) = bind::evaluate(target, &[], params, context)? else {
                return Ok(());
            };
            // NULLS LAST. Find the first matching leading key.
            let mut high = end;
            while start < high {
                let mid = (start + high) / 2;
                if keys[mid * width].is_some_and(|v| v < n) {
                    start = mid + 1;
                } else {
                    high = mid;
                }
            }
            end = start;
            while end * width < keys.len() && keys[end * width] == Some(n) {
                end += 1;
            }
        }
        let mut row = vec![Value::Null; table.columns.len()];
        for key in keys[start * width..end * width].chunks_exact(width) {
            context.check_timeout()?;
            for (&slot, &n) in self.index.columns.iter().zip(key) {
                row[slot] = n.map_or(Value::Null, Value::Integer);
            }
            if (self.target.is_some()
                || bind::evaluate(self.filter, &row, params, context)? == Value::Bool(true))
                && !visit(&row)?
            {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn explain(
        &self,
        query: &PreparedSelect<'_>,
        target: &str,
        lines: &mut Vec<String>,
        depth: usize,
    ) -> Result<()> {
        fn render(
            expr: &Bound,
            outer: &PreparedSelect<'_>,
            source: &PreparedSelect<'_>,
        ) -> Result<String> {
            match &expr.kind {
                Kind::Binary(op, l, r) => Ok(format!(
                    "({} {} {})",
                    render(l, outer, source)?,
                    op.to_uppercase(),
                    render(r, outer, source)?
                )),
                Kind::ScalarSelect(0) => Ok("(SubPlan 1)".into()),
                Kind::Parameter(i) => {
                    let offset = i
                        .checked_sub(outer.parameter_types.len())
                        .ok_or_else(explain::unsupported)?;
                    let &(slot, _) = source
                        .outer_parameters
                        .get(offset)
                        .ok_or_else(explain::unsupported)?;
                    let col = &outer.plans[0].columns[slot];
                    Ok(format!(
                        "{}.{}",
                        quote(col.qualifier.as_deref().ok_or_else(explain::unsupported)?),
                        quote(&col.name)
                    ))
                }
                _ => explain::expression(expr, &source.plans, false),
            }
        }
        let Some(inner) = &self.subplan else {
            return Err(explain::unsupported());
        };
        explain::node(
            lines,
            depth,
            &format!(
                "Index Only Scan using {} on {target}",
                quote(&self.index.name)
            ),
        );
        explain::detail(lines, depth, "Filter", &render(self.filter, query, query)?);
        lines.push(format!("{}SubPlan 1", " ".repeat(depth * 6 + 2)));
        let sub = &query.memberships[0];
        let mut indent = depth * 6 + 4;
        if sub.count.is_some() {
            lines.push(format!("{}->  Limit", " ".repeat(indent)));
            indent += 6;
        }
        let SourceKind::Table(_, name) = &sub.plans[0].kind else {
            return Err(explain::unsupported());
        };
        let mut relation = quote(name);
        if let Some(alias) = sub.plans[0].columns[0]
            .qualifier
            .as_deref()
            .filter(|a| *a != name)
        {
            relation.push(' ');
            relation.push_str(&quote(alias));
        }
        lines.push(format!(
            "{}->  Index Only Scan using {} on {relation}",
            " ".repeat(indent),
            quote(&inner.index.name)
        ));
        lines.push(format!(
            "{}Index Cond: {}",
            " ".repeat(indent + 6),
            render(inner.filter, query, sub)?
        ));
        Ok(())
    }
}
