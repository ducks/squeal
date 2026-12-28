use super::*;
use crate::sql::{order::Key, regclass::quote};

struct Index<'a> {
    name: &'a str,
    column: usize,
    // Ordinary B-trees persist their row permutation. Primary keys use a
    // sorted key/position cache attached to the immutable row snapshot.
    positions: Option<&'a [usize]>,
}

pub(super) struct Plan<'a> {
    table: &'a Table,
    name: &'a str,
    index: Option<Index<'a>>,
    direction: Option<bool>,
    covering: bool,
    bounds: (i128, i128),
    conditions: Vec<&'a Bound>,
    filters: Vec<&'a Bound>,
}

fn clauses<'a>(expr: &'a Bound, terms: &mut Vec<&'a Bound>) {
    if let Kind::Binary(op, a, b) = &expr.kind {
        if op == "and" {
            clauses(a, terms);
            clauses(b, terms);
            return;
        }
    }
    terms.push(expr);
}

// Inclusive endpoints in a wider domain avoid overflow on strict inequalities.
fn range(expr: &Bound, column: usize) -> Option<(i128, i128)> {
    let Kind::Binary(op, a, b) = &expr.kind else {
        return None;
    };
    let (Kind::Column(slot), Kind::Literal(Value::Integer(value))) = (&a.kind, &b.kind) else {
        return None;
    };
    if *slot != column {
        return None;
    }
    let n = i128::from(*value);
    let min = i128::from(i64::MIN);
    let max = i128::from(i64::MAX);
    Some(match op.as_str() {
        "=" => (n, n),
        ">" => (n + 1, max),
        ">=" => (n, max),
        "<" => (min, n - 1),
        "<=" => (min, n),
        _ => return None,
    })
}

fn indexes(table: &Table) -> impl Iterator<Item = Index<'_>> {
    let primary = table.primary_key.iter().filter_map(|pk| {
        let &[column] = pk.columns.as_slice() else {
            return None;
        };
        (!pk.deferred).then_some(Index {
            name: &pk.name,
            column,
            positions: None,
        })
    });
    let ordinary = table.ordered_indexes.iter().filter_map(|index| {
        if index.predicate.is_some() || index.expressions.is_some() || index.order.is_some() {
            return None;
        }
        Some(Index {
            name: &index.name,
            column: index.columns[0],
            positions: Some(&index.positions),
        })
    });
    primary.chain(ordinary).filter(|index| {
        matches!(
            table.columns[index.column].ty,
            Type::Int2 | Type::Int4 | Type::Int8
        )
    })
}

fn simple(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Literal(_) | Kind::Column(_) => true,
        Kind::Is(arg, None, _) => simple(arg),
        Kind::Binary(op, a, b)
            if matches!(
                op.as_str(),
                "and" | "or" | "=" | "<" | ">" | "<=" | ">=" | "<>" | "!="
            ) =>
        {
            simple(a) && simple(b)
        }
        _ => false,
    }
}

impl<'a> Plan<'a> {
    pub(super) fn build(query: &'a PreparedSelect<'_>) -> Option<Self> {
        let [
            SourcePlan {
                kind: SourceKind::Table(table, name),
                ..
            },
        ] = query.plans.as_slice()
        else {
            return None;
        };
        if query.union.is_some()
            || query.distinct
            || !query.memberships.is_empty()
            || !query.aggregates.is_empty()
            || !query.group_by.is_empty()
            || query.having.is_some()
            || !query.projections.iter().all(simple)
            || query.filter.as_ref().is_some_and(|f| !simple(f))
            || query
                .order
                .iter()
                .any(|(key, _)| matches!(key, Key::Expression(e) if !simple(e)))
        {
            return None;
        }
        let order = match query.order.as_slice() {
            [(key, descending)] => {
                let expr = match key {
                    Key::Expression(expr) => expr,
                    Key::Output(slot) => &query.projections[*slot],
                };
                if let Kind::Column(slot) = expr.kind {
                    Some((slot, *descending))
                } else {
                    None
                }
            }
            _ => None,
        };
        let mut terms = Vec::new();
        if let Some(filter) = &query.filter {
            clauses(filter, &mut terms);
        }
        let mut plan = Self {
            table,
            name,
            index: None,
            direction: None,
            covering: false,
            bounds: (i128::MIN, i128::MAX),
            conditions: Vec::new(),
            filters: terms,
        };
        // Avoid index setup on small analyzed relations. With no statistics,
        // prefer equality probes, then bounded ranges or ordered access.
        if table.estimated_rows.is_some_and(|rows| rows < 128) {
            return Some(plan);
        }
        let mut best = 0;
        for index in indexes(table) {
            let mut score = 0;
            for term in &plan.filters {
                if let Some((lo, hi)) = range(term, index.column) {
                    score = score.max(if lo == hi { 4 } else { 2 });
                }
            }
            if order.is_some_and(|(slot, _)| slot == index.column) {
                score += 1;
            }
            if score > best {
                best = score;
                plan.index = Some(index);
            }
        }
        if let Some(index) = &plan.index {
            plan.direction = order
                .filter(|(slot, _)| *slot == index.column)
                .map(|(_, desc)| desc);
            plan.filters.retain(|term| {
                if let Some((lower, upper)) = range(term, index.column) {
                    plan.bounds.0 = plan.bounds.0.max(lower);
                    plan.bounds.1 = plan.bounds.1.min(upper);
                    plan.conditions.push(term);
                    false
                } else {
                    true
                }
            });
            plan.covering = index.positions.is_none()
                && plan.filters.is_empty()
                && (query.order.is_empty() || plan.direction.is_some())
                && query
                    .projections
                    .iter()
                    .all(|expr| matches!(expr.kind,Kind::Column(col) if col==index.column));
        }
        Some(plan)
    }

    pub(super) fn ordered(&self) -> bool {
        self.direction.is_some()
    }

    pub(super) fn scan(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let rows = &self.table.rows;
        if rows.len() > MAX_ROWS {
            return Err(limit("cross join row limit exceeded"));
        }
        if rows.bytes() > MAX_BYTES {
            return Err(limit("cross join memory limit exceeded"));
        }
        let mut emit = |row: &[Value]| {
            context.check_timeout()?;
            for filter in &self.filters {
                if bind::evaluate(filter, row, parameters, context)? != Value::Bool(true) {
                    return Ok(true);
                }
            }
            visit(row)
        };
        let Some(index) = &self.index else {
            for row in rows {
                if !emit(row)? {
                    break;
                }
            }
            return Ok(());
        };
        if let Some(positions) = index.positions {
            self.walk(
                positions,
                |&position| match rows[position][index.column] {
                    Value::Integer(n) => i128::from(n),
                    Value::Null => i128::MAX,
                    _ => unreachable!("integer index key"),
                },
                |&position| emit(&rows[position]),
            )
        } else {
            let entries = rows.primary(index.column);
            let mut key_row = vec![Value::Null; self.table.columns.len()];
            self.walk(
                &entries,
                |(n, _)| i128::from(*n),
                |&(key, position)| {
                    if self.covering {
                        key_row[index.column] = Value::Integer(key);
                        emit(&key_row)
                    } else {
                        emit(&rows[position])
                    }
                },
            )
        }
    }

    fn walk<T>(
        &self,
        entries: &[T],
        key: impl Fn(&T) -> i128,
        mut emit: impl FnMut(&T) -> Result<bool>,
    ) -> Result<()> {
        let (lower, upper) = self.bounds;
        let start = entries.partition_point(|e| key(e) < lower);
        let end = entries.partition_point(|e| key(e) <= upper);
        let mut matches = entries[start..end.max(start)].iter();
        let backwards = self.direction == Some(true);
        while let Some(entry) = if backwards {
            matches.next_back()
        } else {
            matches.next()
        } {
            if !emit(entry)? {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn explain(&self, query: &PreparedSelect<'_>) -> Result<Output> {
        let mut lines = Vec::new();
        let mut depth = 0;
        if query.count.is_some() || query.offset.is_some() {
            explain::node(&mut lines, depth, "Limit");
            depth += 1;
        }
        if !query.order.is_empty() && !self.ordered() {
            explain::sort(&mut lines, depth, query)?;
            depth += 1;
        }
        let mut target = quote(self.name);
        if let Some(alias) = query.plans[0]
            .columns
            .first()
            .and_then(|c| c.qualifier.as_deref())
            .filter(|name| *name != self.name)
        {
            target.push(' ');
            target.push_str(&quote(alias));
        }
        let scan = if let Some(index) = &self.index {
            let kind = if self.covering {
                "Index Only Scan"
            } else {
                "Index Scan"
            };
            let direction = if self.direction == Some(true) {
                " Backward"
            } else {
                ""
            };
            format!("{kind}{direction} using {} on {target}", quote(index.name))
        } else {
            format!("Seq Scan on {target}")
        };
        explain::node(&mut lines, depth, &scan);
        explain::clauses(
            &mut lines,
            depth,
            "Index Cond",
            &self.conditions,
            &query.plans,
        )?;
        explain::clauses(&mut lines, depth, "Filter", &self.filters, &query.plans)?;
        Ok(explain::output(lines))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{parser::parse, run};

    #[test]
    fn range_walk_seeks_and_stops_after_the_first_requested_key() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE t (key int)", &mut catalog).unwrap();
        run(
            "INSERT INTO t SELECT i FROM generate_series(1024,1,-1) i",
            &mut catalog,
        )
        .unwrap();
        run("CREATE INDEX idx ON t (key)", &mut catalog).unwrap();
        let Statement::Select(stmt) =
            parse("SELECT key FROM t WHERE key>200 AND key<800 ORDER BY key DESC LIMIT 1").unwrap()
        else {
            panic!()
        };
        let query = prepare_select(stmt, &catalog).unwrap();
        let plan = Plan::build(&query).unwrap();
        let entries = plan.index.as_ref().unwrap().positions.unwrap();
        let steps = std::cell::Cell::new(0);
        let mut visited = Vec::new();
        plan.walk(
            entries,
            |&pos| {
                steps.set(steps.get() + 1);
                let Value::Integer(n) = plan.table.rows[pos][0] else {
                    panic!()
                };
                i128::from(n)
            },
            |&pos| {
                visited.push(plan.table.rows[pos][0].clone());
                Ok(false)
            },
        )
        .unwrap();
        assert!(steps.get() <= 24);
        assert_eq!(visited, [Value::Integer(799)]);
    }
}
