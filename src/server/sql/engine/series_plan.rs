use super::*;
use crate::sql::{order::Key, regclass::quote};

struct Scan<'a> {
    slot: usize,
    args: &'a [Bound],
    filters: Vec<&'a Bound>,
    estimate: usize,
}

pub(super) struct Plan<'a> {
    scans: Vec<Scan<'a>>,
    materialize: bool,
    hash: bool,
}

// Keep the hash strategy restricted to single-width key types. Each column
// has one fixed type, so unsigned LSNs and signed integers never mix.
pub(super) fn hash_key(row: &[Value]) -> Vec<Option<i128>> {
    row.iter()
        .map(|value| match value {
            Value::Integer(n) => Some(i128::from(*n)),
            Value::PgLsn(n) => Some(i128::from(*n)),
            Value::Null => None,
            _ => unreachable!("unplanned series hash key"),
        })
        .collect()
}

fn integer(expr: &Bound) -> Option<i128> {
    match &expr.kind {
        Kind::Literal(Value::Integer(n)) => Some(i128::from(*n)),
        Kind::Cast(arg, _) if matches!(expr.ty, Type::Int4 | Type::Int8) => integer(arg),
        _ => None,
    }
}

fn estimate(args: &[Bound]) -> Option<usize> {
    let distance = integer(&args[1])? - integer(&args[0])?;
    let step = if args.len() == 3 {
        integer(&args[2])?
    } else {
        1
    };
    Some((distance.checked_div(step).unwrap_or(0) + 1).clamp(1, MAX_ROWS as i128) as usize)
}

fn push<'a>(expr: &'a Bound, scans: &mut [Scan<'a>]) -> Option<()> {
    let Kind::Binary(op, left, right) = &expr.kind else {
        return None;
    };
    match op.as_str() {
        "and" => {
            push(left, scans)?;
            push(right, scans)
        }
        "=" | "<" | ">" | "<=" | ">=" => {
            let Kind::Column(slot) = left.kind else {
                return None;
            };
            integer(right)?;
            let scan = scans.get_mut(slot)?;
            scan.filters.push(expr);
            // Round the one-third inequality estimate to the nearest row.
            scan.estimate = if op == "=" {
                1
            } else {
                ((scan.estimate + 1) / 3).max(1)
            };
            Some(())
        }
        _ => None,
    }
}

// Window functions and subplans must stay on the general executor.
fn scalar(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Literal(_) | Kind::Column(_) => true,
        Kind::Cast(arg, _) => scalar(arg),
        Kind::Binary(_, left, right) => scalar(left) && scalar(right),
        _ => false,
    }
}

impl<'a> Plan<'a> {
    pub(super) fn build(query: &'a PreparedSelect<'_>) -> Option<Self> {
        if !(1..=3).contains(&query.plans.len())
            || query.union.is_some()
            || !query.memberships.is_empty()
            || !query.group_by.is_empty()
            || !query.aggregates.is_empty()
            || query.having.is_some()
            || query.offset.is_some()
            || query.count.is_some()
            || query.projections.iter().any(|expr| !scalar(expr))
            || query
                .order
                .iter()
                .any(|(key, _)| matches!(key, Key::Expression(e) if !scalar(e)))
        {
            return None;
        }
        let mut scans = Vec::new();
        for (slot, source) in query.plans.iter().enumerate() {
            let SourceKind::Series(args) = &source.kind else {
                return None;
            };
            scans.push(Scan {
                slot,
                args,
                filters: Vec::new(),
                estimate: estimate(args)?,
            });
        }
        if let Some(filter) = &query.filter {
            push(filter, &mut scans)?;
        }
        // Join the smallest estimated inputs first. Materialize their
        // product when a third scan would otherwise rerun the inner loop.
        scans.sort_by_key(|scan| scan.estimate);
        let materialize = scans.len() == 3 && scans[1].estimate > 1 && scans[2].estimate > 1;
        let covered = (0..query.projections.len()).all(|i| {
            query
                .order
                .iter()
                .any(|(key, _)| matches!(key, Key::Output(j) if *j == i))
        });
        let hash = query.distinct && (!covered || scans.len() > 1);
        if hash
            && (query.projections.len() > 16
                || query
                    .projections
                    .iter()
                    .any(|p| !matches!(p.ty, Type::PgLsn | Type::Int2 | Type::Int4 | Type::Int8)))
        {
            return None;
        }
        Some(Self {
            scans,
            materialize,
            hash,
        })
    }

    pub(super) fn hash_distinct(&self) -> bool {
        self.hash
    }

    pub(super) fn scan(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let mut row = vec![Value::Null; self.scans.len()];
        let mut sets = Vec::new();
        let mut candidates = 1;
        for scan in &self.scans {
            let mut values = Vec::new();
            for tuple in series::rows(scan.args, parameters, context)? {
                context.check_timeout()?;
                row[scan.slot] = tuple[0].clone();
                let mut keep = true;
                for filter in &scan.filters {
                    if bind::evaluate(filter, &row, parameters, context)? != Value::Bool(true) {
                        keep = false;
                        break;
                    }
                }
                if keep {
                    values.push(tuple[0].clone());
                }
            }
            candidates *= values.len();
            if candidates > MAX_ROWS {
                return Err(limit("cross join row limit exceeded"));
            }
            sets.push(values);
        }
        if self.materialize {
            let mut pairs = Vec::new();
            for a in &sets[0] {
                for b in &sets[1] {
                    pairs.push((a, b));
                }
            }
            for outer in &sets[2] {
                row[self.scans[2].slot] = outer.clone();
                for (a, b) in &pairs {
                    row[self.scans[0].slot] = (*a).clone();
                    row[self.scans[1].slot] = (*b).clone();
                    if !visit(&row)? {
                        return Ok(());
                    }
                }
            }
        } else {
            nested(&self.scans, &sets, &mut row, visit)?;
        }
        Ok(())
    }
}

fn nested(
    scans: &[Scan<'_>],
    sets: &[Vec<Value>],
    row: &mut [Value],
    visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
) -> Result<bool> {
    let Some((first, rest)) = scans.split_first() else {
        return visit(row);
    };
    for value in &sets[0] {
        row[first.slot] = value.clone();
        if !nested(rest, &sets[1..], row, visit)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn unsupported() -> SqlError {
    SqlError::new("0A000", "EXPLAIN requires a supported integer series plan")
}

pub(super) fn explain(query: &PreparedSelect<'_>) -> Result<Output> {
    let plan = Plan::build(query).ok_or_else(unsupported)?;
    let mut lines = Vec::new();
    let mut depth = 0;
    if query.distinct && !plan.hash {
        node(&mut lines, depth, "Unique");
        depth += 1;
    }
    if !query.order.is_empty() {
        let mut keys = Vec::new();
        for (key, descending) in &query.order {
            let expr = match key {
                Key::Output(slot) => &query.projections[*slot],
                Key::Expression(expr) => expr,
            };
            let mut key = expression(expr, &query.plans, true)?;
            if !matches!(expr.kind, Kind::Column(_)) {
                key = format!("({key})");
            }
            if *descending {
                key.push_str(" DESC");
            }
            keys.push(key);
        }
        node(&mut lines, depth, "Sort");
        detail(&mut lines, depth, "Sort Key", &keys.join(", "));
        depth += 1;
    }
    if plan.hash {
        let keys = query
            .projections
            .iter()
            .map(|expr| expression(expr, &query.plans, true))
            .collect::<Result<Vec<_>>>()?;
        node(&mut lines, depth, "HashAggregate");
        detail(&mut lines, depth, "Group Key", &keys.join(", "));
        depth += 1;
    }
    if plan.materialize {
        node(&mut lines, depth, "Nested Loop");
        function(&mut lines, depth + 1, &plan.scans[2], &query.plans)?;
        node(&mut lines, depth + 1, "Materialize");
        loops(&mut lines, depth + 2, &plan.scans[..2], &query.plans)?;
    } else {
        loops(&mut lines, depth, &plan.scans, &query.plans)?;
    }
    Ok(Output {
        is_query: true,
        relations: Default::default(),
        columns: vec![Column {
            qualifier: None,
            name: "QUERY PLAN".into(),
            ty: Type::Text,
        }],
        rows: lines
            .into_iter()
            .map(|line| vec![Value::Text(line)])
            .collect(),
        tag: "EXPLAIN".into(),
    })
}

fn node(lines: &mut Vec<String>, depth: usize, name: &str) {
    lines.push(if depth == 0 {
        name.into()
    } else {
        format!("{}->  {name}", " ".repeat(depth * 6 - 4))
    });
}
fn detail(lines: &mut Vec<String>, depth: usize, label: &str, value: &str) {
    lines.push(format!("{}{label}: {value}", " ".repeat(depth * 6 + 2)));
}

fn loops(
    lines: &mut Vec<String>,
    depth: usize,
    scans: &[Scan<'_>],
    sources: &[SourcePlan<'_>],
) -> Result<()> {
    let (last, rest) = scans.split_last().expect("at least one series");
    if rest.is_empty() {
        return function(lines, depth, last, sources);
    }
    node(lines, depth, "Nested Loop");
    loops(lines, depth + 1, rest, sources)?;
    function(lines, depth + 1, last, sources)
}

fn function(
    lines: &mut Vec<String>,
    depth: usize,
    scan: &Scan<'_>,
    sources: &[SourcePlan<'_>],
) -> Result<()> {
    let alias = sources[scan.slot].columns[0]
        .qualifier
        .as_deref()
        .ok_or_else(unsupported)?;
    let mut name = String::from("Function Scan on generate_series");
    if alias != "generate_series" {
        name.push(' ');
        name.push_str(&quote(alias));
    }
    node(lines, depth, &name);
    let filters = scan
        .filters
        .iter()
        .map(|filter| expression(filter, sources, false))
        .collect::<Result<Vec<_>>>()?;
    let text = match filters.as_slice() {
        [] => return Ok(()),
        [one] => one.clone(),
        _ => format!("({})", filters.join(" AND ")),
    };
    detail(lines, depth, "Filter", &text);
    Ok(())
}

fn expression(expr: &Bound, sources: &[SourcePlan<'_>], qualify: bool) -> Result<String> {
    let render = |e| expression(e, sources, qualify);
    Ok(match &expr.kind {
        Kind::Column(i) => {
            let col = &sources[*i].columns[0];
            let name = quote(&col.name);
            if qualify && sources.len() > 1 {
                format!(
                    "{}.{name}",
                    quote(col.qualifier.as_deref().ok_or_else(unsupported)?)
                )
            } else {
                name
            }
        }
        Kind::Literal(Value::Integer(n)) => n.to_string(),
        Kind::Literal(Value::Text(s)) if expr.ty == Type::Text => {
            format!("'{}'::text", s.replace('\'', "''"))
        }
        Kind::Binary(op, a, b) => format!("({} {op} {})", render(a)?, render(b)?),
        Kind::Cast(arg, _) => format!("({})::{}", render(arg)?, expr.ty.display_name()),
        _ => return Err(unsupported()),
    })
}
