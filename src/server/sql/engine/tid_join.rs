use super::*;
use crate::sql::{parser::JoinType, regclass::quote};
use explain::{detail, node};
use heap::Tid;

enum Method {
    Nested,
    Hash,
    Merge,
}

struct Input<'a> {
    table: &'a Table,
    name: &'a str,
    alias: &'a str,
    offset: usize,
    filter: Option<&'a Bound>,
}
impl<'a> Input<'a> {
    fn bind(source: &'a SourcePlan<'_>, offset: usize) -> Option<Self> {
        let SourceKind::Heap(table, name, None) = &source.kind else {
            return None;
        };
        Some(Self {
            table,
            name,
            alias: source.columns.last()?.qualifier.as_deref()?,
            offset,
            filter: None,
        })
    }
    fn scan(&self, parameters: &[Value], context: EvaluationContext) -> Result<Vec<(Tid, usize)>> {
        let layout = self.table.layout();
        let mut entries = Vec::new();
        for (i, &key) in layout.live.iter().enumerate() {
            context.check_timeout()?;
            if let Some(filter) = self.filter {
                let mut row = vec![Value::Null; self.offset];
                self.append(&mut row, (key, i));
                if bind::evaluate(filter, &row, parameters, context)? != Value::Bool(true) {
                    continue;
                }
            }
            entries.push((key, i));
        }
        Ok(entries)
    }
    fn append(&self, row: &mut Vec<Value>, ((b, o), i): (Tid, usize)) {
        row.extend_from_slice(&self.table.rows[i]);
        row.push(Value::Tid(b, o));
    }
    fn relation(&self) -> String {
        if self.alias == self.name {
            quote(self.name)
        } else {
            format!("{} {}", quote(self.name), quote(self.alias))
        }
    }
    fn explain(
        &self,
        lines: &mut Vec<String>,
        depth: usize,
        sort: bool,
        query: &PreparedSelect<'_>,
    ) -> Result<()> {
        if sort {
            node(lines, depth, "Sort");
            detail(
                lines,
                depth,
                "Sort Key",
                &format!("{}.ctid", quote(self.alias)),
            );
        }
        let depth = depth + usize::from(sort);
        node(lines, depth, &format!("Seq Scan on {}", self.relation()));
        if let Some(f) = self.filter {
            detail(
                lines,
                depth,
                "Filter",
                &explain::expression(f, &query.plans, false)?,
            )
        }
        Ok(())
    }
}

pub(super) struct Plan<'a> {
    left: Input<'a>,
    right: Input<'a>,
    outer: bool,
    count: bool,
    method: Method,
}
impl<'a> Plan<'a> {
    pub(super) fn build(query: &'a PreparedSelect<'_>, hash: bool) -> Option<Self> {
        let [
            SourcePlan {
                kind: SourceKind::Join(a, b, on, join),
                columns,
            },
        ] = query.plans.as_slice()
        else {
            return None;
        };
        let mut left = Input::bind(a, 0)?;
        let mut right = Input::bind(b, a.columns.len())?;
        let outer = matches!(join, JoinType::Left);
        let Kind::Binary(op, l, r) = &on.kind else {
            return None;
        };
        let (Kind::Column(i), Kind::Column(j)) = (&l.kind, &r.kind) else {
            return None;
        };
        if op != "="
            || (*i, *j) != (a.columns.len() - 1, columns.len() - 1)
            || matches!(join, JoinType::Full)
            || query.distinct
            || query.distinct_on.is_some()
            || query.window.is_some()
            || !query.group_by.is_empty()
            || query.having.is_some()
            || !query.order.is_empty()
            || query.count.is_some()
            || query.offset.is_some()
            || !query.memberships.is_empty()
        {
            return None;
        }
        let count = matches!(query.aggregates.as_slice(),[agg] if agg.counts_rows())
            && matches!(query.projections.as_slice(),[Bound{kind:Kind::Column(index),..}] if *index==columns.len());
        if !count
            && (!query.aggregates.is_empty()
                || !query
                    .projections
                    .iter()
                    .all(|p| matches!(p.kind, Kind::Column(_))))
        {
            return None;
        }
        if let Some(filter) = &query.filter {
            let Kind::Binary(_, x, y) = &filter.kind else {
                return None;
            };
            let (Kind::Column(i), Kind::Literal(_)) = (&x.kind, &y.kind) else {
                return None;
            };
            if *i < right.offset {
                left.filter = Some(filter)
            } else if !outer {
                right.filter = Some(filter)
            } else {
                return None;
            }
        }
        let method = if hash {
            Method::Hash
        } else if left.filter.is_some() || outer {
            Method::Nested
        } else {
            Method::Merge
        };
        Some(Self {
            left,
            right,
            outer,
            count,
            method,
        })
    }
    pub(super) fn execute(
        &self,
        query: &PreparedSelect<'_>,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let mut left = self.left.scan(parameters, context)?;
        let mut right = self.right.scan(parameters, context)?;
        let mut count = 0;
        let mut bytes = 0usize;
        let mut emit = |entry: (Tid, usize), matched: Option<usize>| -> Result<bool> {
            context.check_timeout()?;
            if matched.is_none() && !self.outer {
                return Ok(true);
            }
            count += 1;
            if self.count {
                return Ok(true);
            }
            let mut row = Vec::new();
            self.left.append(&mut row, entry);
            if let Some(i) = matched {
                self.right.append(&mut row, (entry.0, i))
            } else {
                row.resize(query.plans[0].columns.len(), Value::Null)
            }
            let mut output = Vec::new();
            for p in &query.projections {
                let value = bind::evaluate(p, &row, parameters, context)?;
                bytes = bytes.saturating_add(value.bytes());
                if bytes > MAX_BYTES {
                    return Err(limit("query result memory limit exceeded"));
                }
                output.push(value)
            }
            visit(&output)
        };
        match self.method {
            Method::Nested => {
                right.sort_unstable();
                for entry in left {
                    let found = right
                        .binary_search_by_key(&entry.0, |p| p.0)
                        .ok()
                        .map(|j| right[j].1);
                    if !emit(entry, found)? {
                        break;
                    }
                }
            }
            Method::Hash => {
                let index = right
                    .into_iter()
                    .collect::<std::collections::HashMap<_, _>>();
                for entry in left {
                    if !emit(entry, index.get(&entry.0).copied())? {
                        break;
                    }
                }
            }
            Method::Merge => {
                left.sort_unstable();
                right.sort_unstable();
                let mut right = right.into_iter().peekable();
                for entry in left {
                    while right.peek().is_some_and(|p| p.0 < entry.0) {
                        right.next();
                    }
                    if !emit(entry, right.peek().filter(|p| p.0 == entry.0).map(|p| p.1))? {
                        break;
                    }
                }
            }
        }
        if self.count {
            visit(&[Value::Integer(count)])?;
        }
        Ok(())
    }
    pub(super) fn explain(&self, query: &PreparedSelect<'_>) -> Result<Output> {
        let mut lines = Vec::new();
        let d = usize::from(self.count);
        if self.count {
            node(&mut lines, 0, "Aggregate")
        }
        let l = quote(self.left.alias);
        let r = quote(self.right.alias);
        match self.method {
            Method::Nested => {
                node(
                    &mut lines,
                    d,
                    if self.outer {
                        "Nested Loop Left Join"
                    } else {
                        "Nested Loop"
                    },
                );
                self.left.explain(&mut lines, d + 1, false, query)?;
                node(
                    &mut lines,
                    d + 1,
                    &format!("Tid Scan on {}", self.right.relation()),
                );
                detail(&mut lines, d + 1, "TID Cond", &format!("({l}.ctid = ctid)"));
            }
            Method::Hash | Method::Merge => {
                let merge = matches!(self.method, Method::Merge);
                let op = if merge { "Merge" } else { "Hash" };
                let kind = if self.outer { "Left Join" } else { "Join" };
                node(&mut lines, d, &format!("{op} {kind}"));
                detail(
                    &mut lines,
                    d,
                    &format!("{op} Cond"),
                    &format!("({l}.ctid = {r}.ctid)"),
                );
                self.left.explain(&mut lines, d + 1, merge, query)?;
                if !merge {
                    node(&mut lines, d + 1, "Hash")
                }
                self.right
                    .explain(&mut lines, d + 1 + usize::from(!merge), merge, query)?;
            }
        }
        Ok(explain::output(lines))
    }
}
