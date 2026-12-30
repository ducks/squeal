// Group a correlated sample by one integer key from the outer relation.
// A requested ascending key order can use a sorted input, otherwise retain
// an aggregate state per key in a hash index.
use super::explain::{detail, node, output, unsupported};
use super::*;
use crate::sql::{order::Key, parser::SetOp, regclass::quote};

pub(super) struct Plan {
    slot: usize,
    sorted: bool,
}

impl Plan {
    pub(super) fn build(query: &PreparedSelect<'_>, hashagg: bool) -> Option<Self> {
        let [
            outer,
            SourcePlan {
                kind: SourceKind::Sample(scan),
                ..
            },
        ] = query.plans.as_slice()
        else {
            return None;
        };
        let [
            Bound {
                kind: Kind::Column(slot),
                ty: Type::Int2 | Type::Int4 | Type::Int8,
                ..
            },
        ] = query.group_by.as_slice()
        else {
            return None;
        };
        if *slot >= outer.columns.len()
            || scan.projection != sample::Projection::LateralRows
            || query.aggregates.is_empty()
            || query.filter.is_some()
            || query.distinct
            || query.having.is_some()
            || query.count.is_some()
            || query.offset.is_some()
            || query.union.is_some()
            || !query.memberships.is_empty()
            || query.window.is_some()
        {
            return None;
        }
        let sorted = match query.order.as_slice() {
            [] => !hashagg,
            [(key, false)] => {
                let e = match key {
                    Key::Output(i) => query.projections.get(*i)?,
                    Key::Expression(e) => e,
                };
                if !matches!(e.kind,Kind::Column(i) if i==*slot) {
                    return None;
                }
                true
            }
            _ => return None,
        };
        Some(Self {
            slot: *slot,
            sorted,
        })
    }

    pub(super) fn scan(
        &self,
        query: &PreparedSelect<'_>,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let mut rows = scan_rows(&query.plans, parameters, context)?.into_owned();
        if self.sorted {
            rows.sort_by(|a, b| crate::sql::order::compare(&a[self.slot], &b[self.slot]));
        }
        let mut groups = Vec::<(Vec<Value>, aggregate::State)>::new();
        let mut positions = std::collections::HashMap::new();
        let mut bytes = 0;
        for row in rows {
            let key = match row[self.slot] {
                Value::Integer(n) => Some(n),
                Value::Null => None,
                _ => return Err(unsupported()),
            };
            let index = if self.sorted {
                if groups
                    .last()
                    .is_some_and(|(last, _)| last[self.slot] == row[self.slot])
                {
                    groups.len() - 1
                } else {
                    groups.len()
                }
            } else {
                *positions.entry(key).or_insert(groups.len())
            };
            if index == groups.len() {
                bytes = write::budget(bytes, row.iter().map(Value::bytes).sum())?;
                groups.push((row.clone(), aggregate::State::default()));
            }
            let totals = &mut groups[index].1;
            let previous = totals.bytes();
            totals.accumulate(&query.aggregates, &row, parameters, context)?;
            bytes = write::budget(bytes - previous, totals.bytes())?;
        }
        for (mut row, state) in groups {
            state.append(&query.aggregates, &mut row)?;
            if !visit(&row)? {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn explain(
        &self,
        query: &PreparedSelect<'_>,
        context: EvaluationContext,
    ) -> Result<Output> {
        let [
            outer,
            SourcePlan {
                kind: SourceKind::Sample(scan),
                ..
            },
        ] = query.plans.as_slice()
        else {
            return Err(unsupported());
        };
        let SourceKind::Table(_, name) = &scan.input else {
            return Err(unsupported());
        };
        if scan.repeat.is_some() || integer_column_for_sample(&scan.percent) != Some(self.slot) {
            return Err(unsupported());
        }
        let mut outer_lines = Vec::new();
        let depth = 2 + usize::from(self.sorted);
        let (key, argument) = match &outer.kind {
            SourceKind::Derived(inner, false)
                if inner.plans.is_empty()
                    && inner.projections.iter().all(sample::constant)
                    && inner.union.as_ref().is_some_and(|tail| {
                        tail.arms.iter().all(|(op, p)| {
                            *op == SetOp::Union(true)
                                && p.scalar_result()
                                && p.projections.iter().all(sample::constant)
                        })
                    }) =>
            {
                node(&mut outer_lines, depth, r#"Values Scan on "*VALUES*""#);
                let field = format!(r#""*VALUES*".column{}"#, self.slot + 1);
                (field.clone(), field)
            }
            SourceKind::FullUsing(left, right, l, r) if self.slot + 1 == outer.columns.len() => {
                let value = |input: &SourcePlan<'_>, slot: usize| -> Result<String> {
                    let SourceKind::Derived(p, false) = &input.kind else {
                        return Err(unsupported());
                    };
                    if !p.scalar_result() || !p.projections.iter().all(sample::constant) {
                        return Err(unsupported());
                    }
                    let text = bind::evaluate(&p.projections[slot], &[], &[], context)?
                        .wire_with_context(context)
                        .ok_or_else(unsupported)?;
                    Ok(format!("({text})"))
                };
                let a = value(left, *l)?;
                let b = value(right, *r)?;
                node(&mut outer_lines, depth, "Hash Full Join");
                detail(
                    &mut outer_lines,
                    depth,
                    "Hash Cond",
                    &format!("({a} = {b})"),
                );
                node(&mut outer_lines, depth + 1, "Result");
                node(&mut outer_lines, depth + 1, "Hash");
                node(&mut outer_lines, depth + 2, "Result");
                let argument = format!("COALESCE({a}, {b})");
                (format!("({argument})"), argument)
            }
            _ => return Err(unsupported()),
        };
        let mut lines = Vec::new();
        node(
            &mut lines,
            0,
            if self.sorted {
                "GroupAggregate"
            } else {
                "HashAggregate"
            },
        );
        detail(&mut lines, 0, "Group Key", &key);
        if self.sorted {
            node(&mut lines, 1, "Sort");
            detail(&mut lines, 1, "Sort Key", &key);
        }
        node(&mut lines, depth - 1, "Nested Loop");
        lines.extend(outer_lines);
        node(
            &mut lines,
            depth,
            &format!("Sample Scan on {}", quote(name)),
        );
        detail(
            &mut lines,
            depth,
            "Sampling",
            &format!("{} ({argument})", scan.method.name()),
        );
        Ok(output(lines))
    }
}

fn integer_column_for_sample(arg: &Bound) -> Option<usize> {
    match &arg.kind {
        Kind::Cast(inner, _) if arg.ty == Type::Float4 => integer_column(inner),
        _ => integer_column(arg),
    }
}
