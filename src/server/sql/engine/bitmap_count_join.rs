use super::*;
use crate::sql::{parser::JoinType, regclass::quote};
use explain::{detail, node};

struct Input<'a> {
    table: &'a Table,
    index: &'a ordered_index::Definition,
    name: &'a str,
    alias: &'a str,
    column: usize,
}
impl<'a> Input<'a> {
    fn build(source: &'a SourcePlan<'_>, column: usize) -> Option<Self> {
        let SourceKind::Table(table, name) = &source.kind else {
            return None;
        };
        if source.columns.get(column)?.ty != Type::Int4 {
            return None;
        }
        let index = table.ordered_indexes.iter().find(|i| {
            i.columns.as_ref() == [column]
                && i.expressions.is_none()
                && i.order.is_none()
                && i.predicate.is_none()
        })?;
        Some(Self {
            table,
            index,
            name,
            alias: source.columns[column].qualifier.as_deref().unwrap_or(name),
            column,
        })
    }
    fn relation(&self) -> String {
        if self.name == self.alias {
            quote(self.name)
        } else {
            format!("{} {}", quote(self.name), quote(self.alias))
        }
    }
    fn key(&self) -> String {
        quote(&self.table.columns[self.column].name)
    }
    fn entries(&self, n: i64) -> &[usize] {
        let entries = &self.index.positions;
        let lo = entries.partition_point(
            |&i| matches!(self.table.rows[i][self.column],Value::Integer(x) if x<n),
        );
        let hi = entries.partition_point(
            |&i| matches!(self.table.rows[i][self.column],Value::Integer(x) if x<=n),
        );
        &entries[lo..hi]
    }
    fn bitmap(&self, n: i64) -> Vec<usize> {
        let mut bits = vec![0u64; self.table.rows.len().div_ceil(64)];
        for &i in self.entries(n) {
            bits[i / 64] |= 1 << (i % 64);
        }
        let mut positions = Vec::new();
        for (page, mut word) in bits.into_iter().enumerate() {
            while word != 0 {
                positions.push(page * 64 + word.trailing_zeros() as usize);
                word &= word - 1;
            }
        }
        positions
    }
    fn explain_bitmap(&self, lines: &mut Vec<String>, depth: usize, n: i64, filter: Option<&str>) {
        let condition = format!("({} = {n})", self.key());
        node(
            lines,
            depth,
            &format!("Bitmap Heap Scan on {}", self.relation()),
        );
        detail(lines, depth, "Recheck Cond", &condition);
        if let Some(filter) = filter {
            detail(lines, depth, "Filter", filter)
        }
        node(
            lines,
            depth + 1,
            &format!("Bitmap Index Scan on {}", quote(&self.index.name)),
        );
        detail(lines, depth + 1, "Index Cond", &condition);
    }
}

pub(super) struct Plan<'a> {
    left: Input<'a>,
    right: Input<'a>,
    filter: &'a Bound,
    value: i64,
    cross: bool,
    outer: bool,
}

fn references(term: &Bound, offset: usize) -> Option<u8> {
    match &term.kind {
        Kind::Column(i) if term.ty == Type::Int4 => Some(if *i < offset { 1 } else { 2 }),
        Kind::Literal(Value::Integer(_)) => Some(0),
        Kind::Binary(op, a, b) if matches!(op.as_str(), "or" | "=" | "<" | ">" | "<=" | ">=") => {
            Some(references(a, offset)? | references(b, offset)?)
        }
        _ => None,
    }
}

impl<'a> Plan<'a> {
    pub(super) fn build(
        query: &'a PreparedSelect<'_>,
        scans: crate::sql::settings::ScanSettings,
    ) -> Option<Self> {
        if !scans.bitmapscan
            || !scans.indexscan
            || !scans.indexonlyscan
            || query.distinct
            || query.distinct_on.is_some()
            || query.window.is_some()
            || !query.group_by.is_empty()
            || query.having.is_some()
            || !query.order.is_empty()
            || query.count.is_some()
            || query.offset.is_some()
            || !query.memberships.is_empty()
            || query.union.is_some()
        {
            return None;
        }
        let (a, b, expr, outer) = match query.plans.as_slice() {
            [a, b] => (a, b, query.filter.as_ref()?, false),
            [
                SourcePlan {
                    kind: SourceKind::Join(a, b, on, join @ (JoinType::Inner | JoinType::Left)),
                    ..
                },
            ] if query.filter.is_none() => {
                (a.as_ref(), b.as_ref(), on, matches!(join, JoinType::Left))
            }
            _ => return None,
        };
        let offset = a.columns.len();
        if !matches!(query.aggregates.as_slice(),[agg] if agg.counts_rows())
            || !matches!(query.projections.as_slice(),[Bound{kind:Kind::Column(i),..}] if *i==offset+b.columns.len())
        {
            return None;
        }
        let mut terms = Vec::new();
        table_plan::clauses(expr, &mut terms);
        let (mut fixed, mut pair, mut residual) = (None, None, None);
        for term in terms {
            let Kind::Binary(op, l, r) = &term.kind else {
                return None;
            };
            match (op.as_str(), &l.kind, &r.kind) {
                ("=", Kind::Column(i), Kind::Literal(Value::Integer(n)))
                    if *i < offset && fixed.is_none() =>
                {
                    fixed = Some((*i, *n))
                }
                ("=", Kind::Column(i), Kind::Column(j)) if pair.is_none() => {
                    pair = Some(((*i).min(*j), (*i).max(*j)))
                }
                ("or", _, _) if residual.is_none() => residual = Some(term),
                _ => return None,
            }
        }
        let (i, value) = fixed?;
        let (x, y) = pair?;
        if i != x || y < offset {
            return None;
        }
        let filter = residual?;
        let cross = match references(filter, offset)? {
            2 => false,
            3 if !outer => true,
            _ => return None,
        };
        let left = Input::build(a, i)?;
        let right = Input::build(b, y - offset)?;
        if cross
            && left
                .entries(value)
                .len()
                .saturating_mul(right.entries(value).len())
                > 1_000_000
        {
            return None;
        }
        Some(Self {
            left,
            right,
            value,
            filter,
            cross,
            outer,
        })
    }
    pub(super) fn execute(
        &self,
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        if self.outer {
            // Only one key passes the outer ON predicate. Its first inner
            // probe supplies the cardinality for all repeats of that key.
            let mut memo = None;
            let mut count = 0i64;
            let width = self.left.table.columns.len();
            let mut row = vec![Value::Null; width];
            for &value in self.left.table.rows.integer_keys(self.left.index).iter() {
                context.check_timeout()?;
                if value != Some(self.value) {
                    count += 1;
                    continue;
                }
                let hits = if let Some(hits) = memo {
                    hits
                } else {
                    let mut hits = 0i64;
                    for &pos in self.right.entries(self.value) {
                        context.check_timeout()?;
                        row.truncate(width);
                        row.extend_from_slice(&self.right.table.rows[pos]);
                        if bind::evaluate(self.filter, &row, &[], context)? == Value::Bool(true) {
                            hits += 1;
                        }
                    }
                    memo = Some(hits);
                    hits
                };
                count += hits.max(1);
            }
            visit(&[Value::Integer(count)])?;
            return Ok(());
        }
        let rhs = self.right.bitmap(self.value);
        let width = self.left.table.columns.len();
        let mut row = vec![Value::Null; width];
        let mut count = 0i64;
        if self.cross {
            for i in self.left.bitmap(self.value) {
                row.clone_from(&self.left.table.rows[i]);
                for &j in &rhs {
                    context.check_timeout()?;
                    row.truncate(width);
                    row.extend_from_slice(&self.right.table.rows[j]);
                    if bind::evaluate(self.filter, &row, &[], context)? == Value::Bool(true) {
                        count += 1;
                    }
                }
            }
        } else {
            let hits = self.left.entries(self.value).len() as i64;
            for j in rhs {
                context.check_timeout()?;
                row.truncate(width);
                row.extend_from_slice(&self.right.table.rows[j]);
                if bind::evaluate(self.filter, &row, &[], context)? == Value::Bool(true) {
                    count += hits;
                }
            }
        }
        visit(&[Value::Integer(count)])?;
        Ok(())
    }
    pub(super) fn explain(&self, query: &PreparedSelect<'_>) -> Result<Output> {
        let mut lines = vec![];
        node(&mut lines, 0, "Aggregate");
        if self.outer {
            let key = format!("{}.{}", quote(self.left.alias), self.left.key());
            let filter = explain::expression(self.filter, &query.plans, false)?;
            node(&mut lines, 1, "Nested Loop Left Join");
            detail(
                &mut lines,
                1,
                "Join Filter",
                &format!("({key} = {})", self.value),
            );
            node(
                &mut lines,
                2,
                &format!(
                    "Index Only Scan using {} on {}",
                    quote(&self.left.index.name),
                    self.left.relation()
                ),
            );
            node(&mut lines, 2, "Memoize");
            detail(&mut lines, 2, "Cache Key", &key);
            detail(&mut lines, 2, "Cache Mode", "logical");
            node(
                &mut lines,
                3,
                &format!(
                    "Index Scan using {} on {}",
                    quote(&self.right.index.name),
                    self.right.relation()
                ),
            );
            detail(
                &mut lines,
                3,
                "Index Cond",
                &format!("({} = {key})", self.right.key()),
            );
            detail(&mut lines, 3, "Filter", &filter);
            return Ok(explain::output(lines));
        }
        node(&mut lines, 1, "Nested Loop");
        let filter = explain::expression(self.filter, &query.plans, self.cross)?;
        if self.cross {
            detail(&mut lines, 1, "Join Filter", &filter);
            self.left.explain_bitmap(&mut lines, 2, self.value, None);
            node(&mut lines, 2, "Materialize");
            self.right.explain_bitmap(&mut lines, 3, self.value, None);
        } else {
            self.right
                .explain_bitmap(&mut lines, 2, self.value, Some(&filter));
            node(
                &mut lines,
                2,
                &format!(
                    "Index Only Scan using {} on {}",
                    quote(&self.left.index.name),
                    self.left.relation()
                ),
            );
            detail(
                &mut lines,
                2,
                "Index Cond",
                &format!("({} = {})", self.left.key(), self.value),
            );
        }
        Ok(explain::output(lines))
    }
}
