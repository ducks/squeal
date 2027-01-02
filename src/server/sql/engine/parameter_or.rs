// Fold two alternatives on the inner key into an ordered, deduplicated
// probe list for each outer tuple. This retains SQL's OR multiplicity.
use super::*;
use crate::sql::regclass::quote;

struct Input<'a> {
    table: &'a Table,
    name: &'a str,
    alias: &'a str,
}
impl<'a> Input<'a> {
    fn bind(source: &'a SourcePlan<'_>) -> Option<Self> {
        let SourceKind::Table(table, name) = &source.kind else {
            return None;
        };
        if table.columns.len() != source.columns.len() {
            return None;
        }
        Some(Self {
            table,
            name,
            alias: source.columns.first()?.qualifier.as_deref()?,
        })
    }
    fn relation(&self) -> String {
        if self.name == self.alias {
            quote(self.name)
        } else {
            format!("{} {}", quote(self.name), quote(self.alias))
        }
    }
}

pub(super) struct Plan<'a> {
    inner: Input<'a>,
    outer: Input<'a>,
    index: &'a ordered_index::Definition,
    key: usize,
    param: usize,
    literal: i64,
    columns: Vec<usize>,
}

fn equality(expr: &Bound) -> Option<(usize, &Kind)> {
    let Kind::Binary(op, x, y) = &expr.kind else {
        return None;
    };
    let Kind::Column(slot) = x.kind else {
        return None;
    };
    (op == "=" && x.ty == Type::Int4 && y.ty == Type::Int4).then_some((slot, &y.kind))
}

impl<'a> Plan<'a> {
    pub(super) fn build(q: &'a PreparedSelect<'_>, enabled: bool) -> Option<Self> {
        let [a, b] = q.plans.as_slice() else {
            return None;
        };
        if !enabled
            || q.distinct
            || q.distinct_on.is_some()
            || q.window.is_some()
            || !q.group_by.is_empty()
            || q.having.is_some()
            || !q.order.is_empty()
            || q.count.is_some()
            || q.offset.is_some()
            || !q.memberships.is_empty()
            || !q.aggregates.is_empty()
            || q.union.is_some()
        {
            return None;
        }
        let Kind::Binary(op, x, y) = &q.filter.as_ref()?.kind else {
            return None;
        };
        let (key, Kind::Column(other)) = equality(x)? else {
            return None;
        };
        let (slot, Kind::Literal(Value::Integer(literal))) = equality(y)? else {
            return None;
        };
        if op != "or" || key != slot || key >= a.columns.len() {
            return None;
        }
        let param = other.checked_sub(a.columns.len())?;
        b.columns.get(param)?;
        let inner = Input::bind(a)?;
        let outer = Input::bind(b)?;
        let index = inner.table.ordered_indexes.iter().find(|idx| {
            idx.columns.first() == Some(&key)
                && idx.order.is_none()
                && idx.expressions.is_none()
                && idx.predicate.is_none()
                && idx.routine.is_none()
        })?;
        let columns = q
            .projections
            .iter()
            .map(|p| match p.kind {
                Kind::Column(i) if i < a.columns.len() + b.columns.len() => Some(i),
                _ => None,
            })
            .collect::<Option<_>>()?;
        Some(Self {
            inner,
            outer,
            index,
            key,
            param,
            literal: *literal,
            columns,
        })
    }

    pub(super) fn execute(
        &self,
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let table = self.inner.table;
        let positions = &self.index.positions;
        let mut matches = 0;
        for row in self.outer.table.rows.iter() {
            context.check_timeout()?;
            let value = match row[self.param] {
                Value::Integer(n) => n,
                Value::Null => self.literal,
                _ => return Err(limit("invalid integer join key")),
            };
            let mut keys = [self.literal, value];
            keys.sort_unstable();
            for &key in &keys[..1 + usize::from(value != self.literal)] {
                let from = positions.partition_point(
                    |&i| matches!(table.rows[i][self.key],Value::Integer(n) if n<key),
                );
                for &i in &positions[from..] {
                    let tuple = &table.rows[i];
                    if tuple[self.key] != Value::Integer(key) {
                        break;
                    }
                    matches += 1;
                    if matches > MAX_ROWS {
                        return Err(limit("index join row limit exceeded"));
                    }
                    context.check_timeout()?;
                    let result: Vec<_> = self
                        .columns
                        .iter()
                        .map(|&i| {
                            if i < tuple.len() {
                                tuple[i].clone()
                            } else {
                                row[i - tuple.len()].clone()
                            }
                        })
                        .collect();
                    if !visit(&result)? {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn explain(&self) -> Output {
        let mut lines = Vec::new();
        explain::node(&mut lines, 0, "Nested Loop");
        explain::node(
            &mut lines,
            1,
            &format!("Seq Scan on {}", self.outer.relation()),
        );
        explain::node(
            &mut lines,
            1,
            &format!(
                "Index Scan using {} on {}",
                quote(&self.index.name),
                self.inner.relation()
            ),
        );
        explain::detail(
            &mut lines,
            1,
            "Index Cond",
            &format!(
                "({} = ANY (ARRAY[{}.{}, {}]))",
                quote(&self.inner.table.columns[self.key].name),
                quote(self.outer.alias),
                quote(&self.outer.table.columns[self.param].name),
                self.literal
            ),
        );
        explain::output(lines)
    }
}
