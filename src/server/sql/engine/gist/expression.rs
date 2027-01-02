// An indexed circle of constant radius is the Minkowski sum of its
// center and a fixed disk. Probe the tree of exact centers with an
// expanded search rectangle, then recheck the circle against the row.
use super::*;
use crate::sql::{
    float8::{Float8, output::shortest},
    geometry::polygon,
    order::Key,
    regclass::quote,
};

fn constant(b: &Bound) -> Option<Value> {
    if !polygon::constant(b) {
        return None;
    }
    bind::evaluate(b, &[], &[], EvaluationContext::default()).ok()
}
pub(in crate::sql::engine) fn circle(b: &Bound) -> Option<(usize, Float8)> {
    let Kind::Binary(op, a, r) = &b.kind else {
        return None;
    };
    let Kind::Column(i) = a.kind else { return None };
    if op != "circle" || a.ty != POINT {
        return None;
    }
    let Value::Float8(radius) = constant(r)? else {
        return None;
    };
    (radius.get().is_finite() && radius.get() >= 0.).then_some((i, radius))
}
fn format_circle(p: &str, r: Float8) -> String {
    format!("circle({p}, '{}'::double precision)", shortest(r.get()))
}

pub(in crate::sql::engine) struct Scan<'a> {
    index: &'a Definition,
    radius: Float8,
    key: Option<Value>,
    ordered: bool,
}

impl<'a> Scan<'a> {
    pub(in crate::sql::engine) fn resolve(
        table: &'a Table,
        query: &PreparedSelect<'_>,
        count: bool,
    ) -> Option<Self> {
        let (term, ordered) = match (query.filter.as_ref(), query.order.as_slice()) {
            (None, []) if count => (None, false),
            (Some(condition), []) => (Some(condition), false),
            (None, [(Key::Expression(e), false)]) => (Some(e), true),
            _ => return None,
        };
        table.gist_indexes.iter().find_map(|index| {
            let radius = index.circle_radius?;
            let matches_key = |e| circle(e) == Some((index.column, radius));
            let point = |e: &Bound| matches!(e.kind,Kind::Column(i) if i==index.column);
            if !count && !query.projections.iter().all(|p| point(p) || matches_key(p)) {
                return None;
            }
            let key = if let Some(term) = term {
                let Kind::Binary(op, a, b) = &term.kind else {
                    return None;
                };
                let v = constant(b)?;
                match (&v, op.as_str()) {
                    (Value::Scalar(Point, _), "<->") if ordered && matches_key(a) => {}
                    (Value::Scalar(BoxType, _), "<@") if !ordered && point(a) => {}
                    (Value::Scalar(Circle, _), "@>") if !ordered && matches_key(a) => {}
                    _ => return None,
                }
                Some(v)
            } else {
                None
            };
            Some(Self {
                index,
                radius,
                key,
                ordered,
            })
        })
    }

    pub(in crate::sql::engine) fn scan(
        &self,
        table: &Table,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let tree = self.index.tree(table)?;
        let mut row = vec![Value::Null; table.columns.len()];
        let Some(key) = &self.key else {
            for _ in &tree.keys {
                if !emit(&row)? {
                    break;
                }
            }
            return Ok(());
        };
        if self.ordered {
            if !tree.slots.is_empty() {
                return Err(SqlError::new(
                    "0A000",
                    "lossy distance functions are not supported in index-only scans",
                ));
            }
            for _ in &tree.keys {
                if !emit(&row)? {
                    break;
                }
            }
            return Ok(());
        }
        let [lo, hi] = polygon::bounds(key)?;
        let delta = crate::sql::geometry::EPSILON * 2.
            + if matches!(key, Value::Scalar(Circle, _)) {
                self.radius.get()
            } else {
                0.
            };
        let bounds = [lo.map(|x| x - delta), hi.map(|x| x + delta)];
        tree.walk(tree.levels.len() - 1, 0, &bounds, &mut |pos| {
            row[self.index.column] = crate::sql::geometry::point_value(tree.keys[pos][0]);
            emit(&row)
        })?;
        Ok(())
    }

    pub(in crate::sql::engine) fn explain(
        &self,
        query: &PreparedSelect<'_>,
        table: &Table,
        name: &str,
        verbose: bool,
        count: bool,
    ) -> Result<Output> {
        let mut lines = vec![];
        let p = quote(&table.columns[self.index.column].name);
        let name = quote(name);
        let column = if verbose {
            format!("{name}.{p}")
        } else {
            p.clone()
        };
        let expr = format_circle(&column, self.radius);
        let bare = format_circle(&p, self.radius);
        let outputs = query
            .projections
            .iter()
            .map(|e| {
                if circle(e).is_some() {
                    bare.as_str()
                } else {
                    p.as_str()
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let (condition, dist) = match &self.key {
            None => (None, None),
            Some(Value::Scalar(BoxType, s)) => (Some(format!("({column} <@ '{s}'::box)")), None),
            Some(Value::Scalar(Circle, s)) => (Some(format!("(({expr}) @> '{s}'::circle)")), None),
            Some(Value::Scalar(Point, s)) => (
                Some(format!("(({expr}) <-> '{s}'::point)")),
                Some(format!("({bare} <-> '{s}'::point)")),
            ),
            _ => return Err(explain::unsupported()),
        };
        let mut depth = 0;
        if query.count.is_some() || query.offset.is_some() {
            explain::node(&mut lines, 0, "Limit");
            if verbose {
                let top = dist
                    .as_ref()
                    .map_or_else(|| outputs.clone(), |d| format!("{outputs}, ({d})"));
                explain::detail(&mut lines, 0, "Output", &top);
            }
            depth += 1;
        }
        if count {
            explain::node(&mut lines, depth, "Aggregate");
            if verbose {
                explain::detail(&mut lines, depth, "Output", "count(*)")
            }
            depth += 1;
        }
        let schema = if verbose { "public." } else { "" };
        explain::node(
            &mut lines,
            depth,
            &format!(
                "Index Only Scan using {} on {schema}{name}",
                quote(&self.index.name)
            ),
        );
        if !count && verbose {
            let out = dist.map_or_else(|| outputs.clone(), |d| format!("{outputs}, {d}"));
            explain::detail(&mut lines, depth, "Output", &out);
        }
        if let Some(sql) = condition {
            explain::detail(
                &mut lines,
                depth,
                if self.ordered {
                    "Order By"
                } else {
                    "Index Cond"
                },
                &sql,
            )
        }
        Ok(explain::output(lines))
    }
}
