use super::*;
use crate::sql::regclass::quote;
use heap::Tid;
use std::ops::Bound as Endpoint;

pub(super) struct Scan<'a> {
    table: &'a Table,
    name: &'a str,
    lower: Endpoint<Tid>,
    upper: Endpoint<Tid>,
    equality: bool,
    count: Option<&'a Count>,
}

impl<'a> Scan<'a> {
    pub(super) fn plan(
        query: &'a PreparedSelect<'_>,
        scans: crate::sql::settings::ScanSettings,
    ) -> Option<Self> {
        let [
            SourcePlan {
                kind: SourceKind::Heap(table, name, count),
                ..
            },
        ] = query.plans.as_slice()
        else {
            return None;
        };
        if query.union.is_some()
            || query.window.is_some()
            || query.distinct
            || !query.order.is_empty()
            || !query.group_by.is_empty()
            || !query.aggregates.is_empty()
            || query.having.is_some()
        {
            return None;
        }
        let mut result = Self {
            table,
            name,
            lower: Endpoint::Unbounded,
            upper: Endpoint::Unbounded,
            equality: false,
            count: count.as_deref(),
        };
        result.condition(query.filter.as_ref()?)?;
        (result.equality || !scans.seqscan).then_some(result)
    }
    fn condition(&mut self, filter: &Bound) -> Option<()> {
        let Kind::Binary(op, a, b) = &filter.kind else {
            return None;
        };
        if op == "and" {
            self.condition(a)?;
            return self.condition(b);
        }
        let column =
            |arg: &Bound| matches!(&arg.kind,Kind::Column(i) if *i==self.table.columns.len());
        let (literal, reverse) = if column(a) {
            (b, false)
        } else if column(b) {
            (a, true)
        } else {
            return None;
        };
        let Kind::Literal(Value::Tid(block, offset)) = literal.kind else {
            return None;
        };
        let tid = (block, offset);
        let inclusive = matches!(op.as_str(), "<=" | ">=" | "=");
        let bound = if inclusive {
            Endpoint::Included(tid)
        } else {
            Endpoint::Excluded(tid)
        };
        if op == "=" {
            if !matches!(self.lower, Endpoint::Unbounded)
                || !matches!(self.upper, Endpoint::Unbounded)
            {
                return None;
            }
            self.equality = true;
            self.lower = bound;
            self.upper = bound;
        } else if matches!(op.as_str(), "<" | "<=" | ">" | ">=") {
            let endpoint = if op.starts_with('<') ^ reverse {
                &mut self.upper
            } else {
                &mut self.lower
            };
            if !matches!(endpoint, Endpoint::Unbounded) {
                return None;
            }
            *endpoint = bound;
        } else {
            return None;
        }
        Some(())
    }
    pub(super) fn scan(
        &self,
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let layout = self.table.layout();
        let mut entries: Vec<_> = layout.live.iter().copied().enumerate().collect();
        entries.sort_unstable_by_key(|p| p.1);
        let start = entries.partition_point(|(_, tid)| match self.lower {
            Endpoint::Unbounded => false,
            Endpoint::Included(t) => *tid < t,
            Endpoint::Excluded(t) => *tid <= t,
        });
        let stop = entries.partition_point(|(_, tid)| match self.upper {
            Endpoint::Unbounded => true,
            Endpoint::Included(t) => *tid <= t,
            Endpoint::Excluded(t) => *tid < t,
        });
        for &(i, (b, o)) in &entries[start.min(stop)..stop] {
            context.check_timeout()?;
            let mut row = self.table.rows[i].clone();
            row.push(Value::Tid(b, o));
            if let Some(cid) = self.table.cid((b, o)) {
                row.push(cid)
            }
            if let Some(count) = self.count {
                row.push(count.value((b, o)))
            }
            if !visit(&row)? {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn explain(&self, query: &PreparedSelect<'_>) -> Result<Output> {
        if query.count.is_some() || query.offset.is_some() {
            return Err(explain::unsupported());
        }
        let mut lines = Vec::new();
        let mut relation = quote(self.name);
        if let Some(alias) = query.plans[0]
            .columns
            .get(self.table.columns.len())
            .and_then(|c| c.qualifier.as_deref())
            .filter(|a| *a != self.name)
        {
            relation.push(' ');
            relation.push_str(&quote(alias));
        }
        let scan = if self.equality {
            "Tid Scan"
        } else {
            "Tid Range Scan"
        };
        let depth = usize::from(self.count.is_some());
        if depth > 0 {
            explain::node(&mut lines, 0, "Nested Loop")
        }
        explain::node(&mut lines, depth, &format!("{scan} on {relation}"));
        let condition = explain::expression(
            query.filter.as_ref().expect("tid scan filter"),
            &query.plans,
            false,
        )?;
        explain::detail(&mut lines, depth, "TID Cond", &condition);
        if let Some(count) = self.count {
            explain::node(&mut lines, 1, "Aggregate");
            explain::node(
                &mut lines,
                2,
                &format!("Tid Range Scan on {}", count.relation),
            );
            explain::detail(&mut lines, 2, "TID Cond", &count.condition);
        }
        Ok(explain::output(lines))
    }
}

// The inner aggregate needs only a count. Seek one end of the matching
// interval for each outer tuple without materializing the join product.
pub(super) struct Count {
    pub(super) output: Column,
    relation: String,
    condition: String,
    addresses: Vec<Tid>,
    upper: bool,
    inclusive: bool,
}
impl Count {
    pub(super) fn value(&self, outer: Tid) -> Value {
        let split = self.addresses.partition_point(|&tid| {
            if self.upper == self.inclusive {
                tid <= outer
            } else {
                tid < outer
            }
        });
        Value::Integer(if self.upper {
            split
        } else {
            self.addresses.len() - split
        } as i64)
    }
}
pub(super) fn lateral(
    query: &mut Select,
    catalog: &Catalog,
    path: crate::sql::SearchPath,
) -> Result<Option<Box<Count>>> {
    use crate::sql::parser::{DerivedMode, ExprKind};
    let [
        outer,
        Source::Derived(inner, Some(alias), DerivedMode::Lateral, labels),
    ] = query.sources.as_slice()
    else {
        return Ok(None);
    };
    let unsupported = || SqlError::new("0A000", "unsupported lateral count query");
    let (Source::Table(base, as_name) | Source::Only(base, as_name)) = outer else {
        return Err(unsupported());
    };
    let outer_name = as_name.as_ref().unwrap_or(&base.name);
    let [source] = inner.sources.as_slice() else {
        return Err(unsupported());
    };
    let (Source::Table(name, inner_alias) | Source::Only(name, inner_alias)) = source else {
        return Err(unsupported());
    };
    let inner_name = inner_alias.as_ref().unwrap_or(&name.name);
    if !labels.is_empty()
        || inner.distinct
        || !inner.unions.is_empty()
        || !inner.memberships.is_empty()
        || !inner.group_by.is_empty()
        || !inner.order.is_empty()
        || inner.limit.is_some()
        || inner.offset.is_some()
        || inner.having.is_some()
        || inner_name == outer_name
        || !catalog.tables.contains_key(&name.name)
        || catalog.has_children(&name.name)
    {
        return Err(unsupported());
    }
    let [
        Item::Expr(
            Expr {
                kind: ExprKind::Call(function, args),
                ..
            },
            label,
        ),
    ] = inner.items.as_slice()
    else {
        return Err(unsupported());
    };
    if function != "count" || !args.is_empty() {
        return Err(unsupported());
    }
    let Some(Expr {
        kind: ExprKind::Binary(op, a, b),
        ..
    }) = &inner.filter
    else {
        return Err(unsupported());
    };
    let matches_column = |expr: &Expr, qualifier: &str| matches!(&expr.kind,ExprKind::Column(Some(q),column) if q==qualifier&&column=="ctid");
    let reverse = if matches_column(a, inner_name) && matches_column(b, outer_name) {
        false
    } else if matches_column(b, inner_name) && matches_column(a, outer_name) {
        true
    } else {
        return Err(unsupported());
    };
    if !matches!(op.as_str(), "<" | ">" | "<=" | ">=") {
        return Err(unsupported());
    }
    let table = table_with_path(catalog, name, path)?;
    if table.columns.iter().any(|c| c.name == "ctid") {
        return Err(unsupported());
    }
    let mut addresses = table.layout().into_owned().live;
    addresses.sort_unstable();
    let mut relation = quote(&name.name);
    if inner_name != &name.name {
        relation.push(' ');
        relation.push_str(&quote(inner_name));
    }
    let outer_col = format!("{}.ctid", quote(outer_name));
    let condition = if reverse {
        format!("({outer_col} {op} ctid)")
    } else {
        format!("(ctid {op} {outer_col})")
    };
    let count = Count {
        output: Column {
            qualifier: Some(alias.clone()),
            name: label.clone().unwrap_or_else(|| "count".into()),
            ty: Type::Int8,
        },
        relation,
        condition,
        addresses,
        upper: op.starts_with('<') ^ reverse,
        inclusive: op.ends_with('='),
    };
    query.sources.pop();
    Ok(Some(Box::new(count)))
}

impl PreparedSelect<'_> {
    pub(in crate::sql) fn record_reads(
        &self,
        catalog: &Catalog,
        scans: crate::sql::settings::ScanSettings,
        locks: &mut BTreeSet<(u32, Option<Tid>)>,
    ) -> Result<()> {
        // The transaction already owns the database mutex. Keep the finer
        // read targets separately for the transaction's lock snapshot.
        let scan = Scan::plan(self, scans);
        for source in &self.plans {
            let name = match &source.kind {
                SourceKind::Table(_, name) | SourceKind::Heap(_, name, _) => name,
                _ => continue,
            };
            let Some(&oid) = catalog.relation_oids.get(name) else {
                continue;
            };
            let mut target = None;
            if let Some(s) = &scan {
                if let (true, Endpoint::Included(tid)) = (s.equality, s.lower) {
                    if !s.table.layout().live.contains(&tid) {
                        continue;
                    }
                    target = Some(tid);
                }
            }
            if locks.len() >= 4096 {
                return Err(limit("predicate lock limit exceeded"));
            }
            locks.insert((oid, target));
        }
        Ok(())
    }
}
