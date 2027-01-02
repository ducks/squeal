use super::*;
use crate::sql::{
    order::{self, Key},
    parser::JoinType,
    regclass::quote,
};

struct Input<'a> {
    table: &'a Table,
    relation: String,
    key: usize,
}

impl<'a> Input<'a> {
    fn bind(source: &SourcePlan<'a>, key: usize) -> Option<Self> {
        let SourceKind::Table(table, name) = &source.kind else {
            return None;
        };
        let col = source.columns.get(key)?;
        if source.columns.len() != table.columns.len()
            || !matches!(col.ty, Type::Int2 | Type::Int4 | Type::Int8)
        {
            return None;
        }
        let alias = col.qualifier.as_deref()?;
        let relation = if name == alias {
            quote(name)
        } else {
            format!("{} {}", quote(name), quote(alias))
        };
        Some(Self {
            table,
            key,
            relation,
        })
    }

    fn sorted(&self, desc: bool) -> Result<Vec<usize>> {
        let rows = &self.table.rows;
        if rows.len() > MAX_ROWS || rows.bytes() > MAX_BYTES {
            return Err(limit("merge join input limit exceeded"));
        }
        // Strict equality cannot match a NULL on either side.
        let mut positions: Vec<_> = (0..rows.len())
            .filter(|&i| rows[i][self.key] != Value::Null)
            .collect();
        positions.sort_unstable_by(|&a, &b| compare(&rows[a][self.key], &rows[b][self.key], desc));
        Ok(positions)
    }

    fn key_at(&self, pos: usize) -> &Value {
        &self.table.rows[pos][self.key]
    }
}

fn compare(a: &Value, b: &Value, desc: bool) -> std::cmp::Ordering {
    let cmp = order::compare(a, b);
    if desc { cmp.reverse() } else { cmp }
}

pub(super) struct Plan<'a> {
    left: Input<'a>,
    right: Input<'a>,
    distinct: usize,
    descending: bool,
    keys: Vec<String>,
    having: Option<String>,
    group: String,
    inner: String,
    secondary: String,
    limit: bool,
}

impl<'a> Plan<'a> {
    pub(super) fn build(q: &PreparedSelect<'a>, hashjoin: bool) -> Option<Self> {
        if hashjoin
            || q.filter.is_some()
            || !q.memberships.is_empty()
            || q.distinct
            || q.distinct_on.is_some()
            || q.window.is_some()
            || q.order.is_empty()
        {
            return None;
        }
        let [source] = q.plans.as_slice() else {
            return None;
        };
        let SourceKind::Join(l, r, on, JoinType::Inner) = &source.kind else {
            return None;
        };
        let width = l.columns.len();
        let (a, b) = equality_pair(on, width)?;
        let [group] = q.group_by.as_slice() else {
            return None;
        };
        if !matches!(group.kind,Kind::Column(i) if i==a) {
            return None;
        }
        let left = Input::bind(l, a)?;
        let right = Input::bind(r, b)?;
        let column = |i: usize| {
            let c = source.columns.get(i)?;
            Some(format!(
                "{}.{}",
                quote(c.qualifier.as_deref()?),
                quote(&c.name)
            ))
        };
        let mut counts = Vec::new();
        let mut first = None;
        for aggregate in &q.aggregates {
            if aggregate.counts_rows() {
                counts.push("count(*)".into());
            } else {
                let index = aggregate.distinct_column()?;
                if !matches!(
                    source.columns.get(index)?.ty,
                    Type::Int2 | Type::Int4 | Type::Int8
                ) {
                    return None;
                }
                first.get_or_insert(index);
                counts.push(format!("count(DISTINCT {})", column(index)?));
            }
        }
        let distinct = first?;
        let group = column(a)?;
        let inner = column(width + b)?;
        let secondary = column(distinct)?;
        let count = |i: usize| counts.get(i.checked_sub(source.columns.len())?);
        let mut keys = Vec::new();
        let mut descending = false;
        for (key, desc) in &q.order {
            let expr = match key {
                Key::Output(i) => &q.projections[*i],
                Key::Expression(e) => e,
            };
            let Kind::Column(i) = expr.kind else {
                return None;
            };
            let mut key = if i == a {
                descending = *desc;
                group.clone()
            } else {
                format!("({})", count(i)?)
            };
            if *desc {
                key.push_str(" DESC");
            }
            keys.push(key);
        }
        let having = if let Some(e) = &q.having {
            let Kind::Binary(op, x, y) = &e.kind else {
                return None;
            };
            let Kind::Literal(Value::Integer(n)) = y.kind else {
                return None;
            };
            Some(format!("({} {op} {n})", count(integer_column(x)?)?))
        } else {
            None
        };
        Some(Self {
            left,
            right,
            distinct,
            keys,
            having,
            group,
            inner,
            secondary,
            descending,
            limit: q.count.is_some() || q.offset.is_some(),
        })
    }

    pub(super) fn scan(
        &self,
        q: &PreparedSelect<'_>,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let left = self.left.sorted(self.descending)?;
        let right = self.right.sorted(self.descending)?;
        let (mut i, mut j, mut seen) = (0, 0, 0usize);
        let width = self.left.table.columns.len();
        let mut pairs = Vec::new();
        let mut row = Vec::new();
        while i < left.len() && j < right.len() {
            context.check_timeout()?;
            let key = self.left.key_at(left[i]);
            match compare(key, self.right.key_at(right[j]), self.descending) {
                std::cmp::Ordering::Less => {
                    i += 1;
                    continue;
                }
                std::cmp::Ordering::Greater => {
                    j += 1;
                    continue;
                }
                std::cmp::Ordering::Equal => {}
            }
            // Remember the inner run's beginning. Each duplicate on the
            // outer side must visit every matching inner row exactly once.
            let mark = j;
            pairs.clear();
            while i < left.len() && self.left.key_at(left[i]) == key {
                j = mark;
                while j < right.len() && self.right.key_at(right[j]) == key {
                    seen += 1;
                    if seen > MAX_ROWS {
                        return Err(limit("merge join result limit exceeded"));
                    }
                    pairs.push((left[i], right[j]));
                    j += 1;
                }
                i += 1;
            }
            let secondary = |&(a, b): &(usize, usize)| {
                if self.distinct < width {
                    &self.left.table.rows[a][self.distinct]
                } else {
                    &self.right.table.rows[b][self.distinct - width]
                }
            };
            pairs.sort_unstable_by(|x, y| order::compare(secondary(x), secondary(y)));
            let mut state = aggregate::State::default();
            for &(a, b) in &pairs {
                context.check_timeout()?;
                row.clear();
                row.extend_from_slice(&self.left.table.rows[a]);
                row.extend_from_slice(&self.right.table.rows[b]);
                state.accumulate(&q.aggregates, &row, parameters, context)?;
                if state.bytes() > MAX_BYTES {
                    return Err(limit("group memory limit exceeded"));
                }
            }
            state.append(&q.aggregates, &mut row)?;
            if !visit(&row)? {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn explain(&self) -> Output {
        use explain::{detail, node};
        let mut lines = Vec::new();
        if self.limit {
            node(&mut lines, 0, "Limit");
        }
        let d = usize::from(self.limit);
        node(&mut lines, d, "Sort");
        detail(&mut lines, d, "Sort Key", &self.keys.join(", "));
        node(&mut lines, d + 1, "GroupAggregate");
        detail(&mut lines, d + 1, "Group Key", &self.group);
        if let Some(filter) = &self.having {
            detail(&mut lines, d + 1, "Filter", filter);
        }
        let dir = if self.descending { " DESC" } else { "" };
        node(&mut lines, d + 2, "Incremental Sort");
        detail(
            &mut lines,
            d + 2,
            "Sort Key",
            &format!("{}{dir}, {}", self.group, self.secondary),
        );
        detail(&mut lines, d + 2, "Presorted Key", &self.group);
        node(&mut lines, d + 3, "Merge Join");
        detail(
            &mut lines,
            d + 3,
            "Merge Cond",
            &format!("({} = {})", self.group, self.inner),
        );
        for (source, key) in [(&self.left, &self.group), (&self.right, &self.inner)] {
            node(&mut lines, d + 4, "Sort");
            detail(&mut lines, d + 4, "Sort Key", &format!("{key}{dir}"));
            node(
                &mut lines,
                d + 5,
                &format!("Seq Scan on {}", source.relation),
            );
        }
        explain::output(lines)
    }
}
