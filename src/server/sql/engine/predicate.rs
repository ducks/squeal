use super::explain::{detail, expression, node, unsupported};
use super::*;
use crate::sql::{parser::JoinType, regclass::quote};

fn column_test(expr: &Bound) -> Option<(usize, bool)> {
    let Kind::Is(operand, None, negate) = &expr.kind else {
        return None;
    };
    let Kind::Column(i) = operand.kind else {
        return None;
    };
    Some((i, *negate))
}

fn proof(expr: &Bound, required: &[bool]) -> Option<bool> {
    if let Some((i, negate)) = column_test(expr) {
        return required.get(i).copied().unwrap_or(false).then_some(negate);
    }
    if let Kind::Binary(op, l, r) = &expr.kind {
        if op == "or" {
            return match (proof(l, required), proof(r, required)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            };
        }
    }
    None
}

fn simplify(source: &mut SourcePlan<'_>) -> Vec<bool> {
    let len = source.columns.len();
    match &mut source.kind {
        SourceKind::Table(t, _) => (0..len).map(|i| t.not_null.contains(&i)).collect(),
        SourceKind::Join(left, right, on, join) => {
            let mut required = simplify(left);
            required.extend(simplify(right));
            if let Some(v) = proof(on, &required) {
                on.kind = Kind::Literal(Value::Bool(v));
            }
            // ON sees both inputs before null extension. Only downstream
            // joins and restrictions lose these proofs.
            match join {
                JoinType::Left => required[left.columns.len()..].fill(false),
                JoinType::Full => required.fill(false),
                JoinType::Inner | JoinType::Cross => {}
            }
            required
        }
        _ => vec![false; len],
    }
}

pub(super) fn optimize(query: &mut PreparedSelect<'_>) {
    let [source] = query.plans.as_mut_slice() else {
        return;
    };
    let required = simplify(source);
    if let Some(f) = &mut query.filter {
        if let (SourceKind::Inherited(parts), Some((column, negate))) =
            (&mut source.kind, column_test(f))
        {
            parts.retain_mut(|part| {
                if part
                    .indexes
                    .get(column)
                    .is_some_and(|i| part.table.not_null.contains(i))
                {
                    return negate;
                }
                part.restriction = Some((column, negate));
                true
            });
            query.filter = None;
        } else if let Some(v) = proof(f, &required) {
            if v {
                query.filter = None;
            } else {
                f.kind = Kind::Literal(Value::Bool(false));
            }
        }
    }
    associate(source);
}

// Move an independent chain to the inner side of a Cartesian left
// join. A nonempty input is necessary: otherwise null extension could
// create a row matching another join whose predicate accepts NULL.
fn associate(source: &mut SourcePlan<'_>) {
    let SourceKind::Join(left, right, on, JoinType::Left) = &mut source.kind else {
        return;
    };
    associate(left);
    let SourceKind::Join(first, second, initial, JoinType::Left) = &left.kind else {
        return;
    };
    if !matches!(initial.kind, Kind::Literal(Value::Bool(true)))
        || !nonempty(second)
        || !matches!(right.kind, SourceKind::Table(..))
        || !matches!(first.kind, SourceKind::Table(..))
    {
        return;
    }
    let mut shifted = on.clone();
    if !shift(&mut shifted, first.columns.len()) {
        return;
    }
    let old = std::mem::replace(&mut source.kind, SourceKind::Working);
    let SourceKind::Join(left, right, _, _) = old else {
        unreachable!()
    };
    let SourceKind::Join(first, second, initial, _) = left.kind else {
        unreachable!()
    };
    let columns = source.columns[first.columns.len()..].to_vec();
    let inner = SourcePlan {
        columns,
        kind: SourceKind::Join(second, right, shifted, JoinType::Left),
    };
    source.kind = SourceKind::Join(first, Box::new(inner), initial, JoinType::Left);
}

fn nonempty(source: &SourcePlan<'_>) -> bool {
    match &source.kind {
        SourceKind::Table(table, _) => !table.rows.is_empty(),
        SourceKind::Join(left, _, _, JoinType::Left) => nonempty(left),
        _ => false,
    }
}

fn shift(expr: &mut Bound, width: usize) -> bool {
    match &mut expr.kind {
        Kind::Column(i) if *i >= width => {
            *i -= width;
            true
        }
        Kind::Literal(_) => true,
        Kind::Is(e, None, _) => shift(e, width),
        Kind::Binary(op, a, b) if matches!(op.as_str(), "=" | "and" | "or") => {
            shift(a, width) && shift(b, width)
        }
        _ => false,
    }
}

pub(super) fn empty(lines: &mut Vec<String>, depth: usize) {
    node(lines, depth, "Result");
    detail(lines, depth, "One-Time Filter", "false");
}

fn scan(lines: &mut Vec<String>, depth: usize, name: &str, alias: &str) {
    let mut target = quote(name);
    if name != alias {
        target.push(' ');
        target.push_str(&quote(alias));
    }
    node(lines, depth, &format!("Seq Scan on {target}"));
}

fn explain_source(source: &SourcePlan<'_>, lines: &mut Vec<String>, depth: usize) -> Result<()> {
    let sources = std::slice::from_ref(source);
    let alias = || {
        source
            .columns
            .first()
            .and_then(|c| c.qualifier.as_deref())
            .ok_or_else(unsupported)
    };
    match &source.kind {
        SourceKind::Table(_, name) => scan(lines, depth, name, alias()?),
        SourceKind::Inherited(parts) => {
            if parts.is_empty() {
                empty(lines, depth);
                return Ok(());
            }
            let append = parts.len() > 1;
            if append {
                node(lines, depth, "Append");
            }
            let depth = depth + usize::from(append);
            for (i, p) in parts.iter().enumerate() {
                let name = if append {
                    format!("{}_{}", alias()?, i + 1)
                } else {
                    alias()?.to_owned()
                };
                scan(lines, depth, &p.name, &name);
                if let Some((slot, negate)) = p.restriction {
                    let key = quote(&source.columns[slot].name);
                    let test = if negate { "IS NOT NULL" } else { "IS NULL" };
                    detail(lines, depth, "Filter", &format!("({key} {test})"));
                }
            }
        }
        SourceKind::Join(a, b, on, JoinType::Left) => {
            node(lines, depth, "Nested Loop Left Join");
            let never = matches!(on.kind, Kind::Literal(Value::Bool(false)));
            if !matches!(on.kind, Kind::Literal(Value::Bool(true))) {
                let filter = if never {
                    "false".into()
                } else {
                    expression(on, sources, true)?
                };
                detail(lines, depth, "Join Filter", &filter);
            }
            explain_source(a, lines, depth + 1)?;
            if never && matches!(b.kind, SourceKind::Table(..)) {
                empty(lines, depth + 1);
            } else {
                node(lines, depth + 1, "Materialize");
                explain_source(b, lines, depth + 2)?;
            }
        }
        SourceKind::Join(a, b, on, JoinType::Full) => {
            node(lines, depth, "Merge Full Join");
            detail(lines, depth, "Merge Cond", &expression(on, sources, true)?);
            let (x, y) = equality_pair(on, a.columns.len()).ok_or_else(unsupported)?;
            for (side, i) in [(a, x), (b, y)] {
                let col = &side.columns[i];
                let key = format!(
                    "{}.{}",
                    quote(col.qualifier.as_deref().ok_or_else(unsupported)?),
                    quote(&col.name)
                );
                node(lines, depth + 1, "Sort");
                detail(lines, depth + 1, "Sort Key", &key);
                explain_source(side, lines, depth + 2)?;
            }
        }
        _ => return Err(unsupported()),
    }
    Ok(())
}

pub(super) fn explain(query: &PreparedSelect<'_>) -> Result<Option<Output>> {
    let [source] = query.plans.as_slice() else {
        return Ok(None);
    };
    if !matches!(
        source.kind,
        SourceKind::Join(..) | SourceKind::Inherited(..)
    ) || query.distinct
        || query.window.is_some()
        || query.filter.is_some()
        || !query.order.is_empty()
        || !query.aggregates.is_empty()
        || !query.group_by.is_empty()
        || query.having.is_some()
        || query.offset.is_some()
        || query.count.is_some()
        || query.union.is_some()
        || !query.memberships.is_empty()
    {
        return Ok(None);
    }
    let mut lines = vec![];
    explain_source(source, &mut lines, 0)?;
    Ok(Some(explain::output(lines)))
}

pub(super) fn full_key(on: &Bound, width: usize) -> Option<(usize, usize)> {
    if let Kind::Binary(op, left, right) = &on.kind {
        if op == "and" {
            return full_key(left, width).or_else(|| full_key(right, width));
        }
    }
    equality_pair(on, width)
}

pub(super) fn full_join(
    left: &SourcePlan<'_>,
    right: &SourcePlan<'_>,
    on: &Bound,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    let (SourceKind::Table(a, _), SourceKind::Table(b, _)) = (&left.kind, &right.kind) else {
        return Err(unsupported());
    };
    fn collect(expr: &Bound, width: usize, keys: &mut Vec<(usize, usize)>) {
        if let Kind::Binary(op, l, r) = &expr.kind {
            if op == "and" {
                collect(l, width, keys);
                collect(r, width, keys);
                return;
            }
        }
        if let Some(pair) = equality_pair(expr, width) {
            keys.push(pair);
        }
    }
    let mut keys = Vec::new();
    collect(on, left.columns.len(), &mut keys);
    if keys.is_empty() {
        return Err(unsupported());
    }
    if a.rows.len().max(b.rows.len()) > MAX_TABLE_ROWS {
        return Err(limit("full join row limit exceeded"));
    }
    // Duplicate ranks can create a quadratic candidate set. Merge on every
    // available conjunctive integer equality before checking residual clauses.
    let compare = |a: &[Value], left_a: bool, b: &[Value], left_b: bool| {
        keys.iter()
            .map(|&(x, y)| {
                super::super::order::compare(
                    &a[if left_a { x } else { y }],
                    &b[if left_b { x } else { y }],
                )
            })
            .find(|o| !o.is_eq())
            .unwrap_or(std::cmp::Ordering::Equal)
    };
    let mut lhs: Vec<_> = a.rows.iter().collect();
    let mut rhs: Vec<_> = b.rows.iter().collect();
    lhs.sort_by(|a, b| compare(a, true, b, true));
    rhs.sort_by(|a, b| compare(a, false, b, false));
    let lnull = vec![Value::Null; left.columns.len()];
    let rnull = vec![Value::Null; right.columns.len()];
    let mut rows = Vec::new();
    let mut bytes = 0usize;
    let mut emit = |l: &[Value], r: &[Value]| -> Result<()> {
        context.check_timeout()?;
        if rows.len() == MAX_TABLE_ROWS {
            return Err(limit("full join row limit exceeded"));
        }
        for value in l.iter().chain(r) {
            bytes = bytes
                .checked_add(value.bytes())
                .filter(|n| *n <= MAX_BYTES)
                .ok_or_else(|| limit("full join memory limit exceeded"))?;
        }
        rows.push(l.iter().chain(r).cloned().collect());
        Ok(())
    };
    let mut candidates = 0;
    let (mut i, mut j) = (0, 0);
    while i < lhs.len() && j < rhs.len() {
        let key = lhs[i];
        let ord = compare(key, true, rhs[j], false);
        if ord.is_lt() || ord.is_eq() && keys.iter().any(|&(x, _)| key[x] == Value::Null) {
            emit(lhs[i], &rnull)?;
            i += 1;
        } else if ord.is_gt() {
            emit(&lnull, rhs[j])?;
            j += 1;
        } else {
            let start = j;
            while j < rhs.len() && compare(key, true, rhs[j], false).is_eq() {
                j += 1;
            }
            let mut matched = vec![false; j - start];
            while i < lhs.len() && compare(key, true, lhs[i], true).is_eq() {
                let mut found = false;
                for (k, row) in rhs[start..j].iter().enumerate() {
                    candidates += 1;
                    if candidates > MAX_TABLE_ROWS {
                        return Err(limit("full join candidate limit exceeded"));
                    }
                    let pair = lhs[i].iter().chain(row.iter()).cloned().collect::<Vec<_>>();
                    if bind::evaluate(on, &pair, parameters, context)? == Value::Bool(true) {
                        found = true;
                        matched[k] = true;
                        emit(lhs[i], row)?;
                    }
                }
                if !found {
                    emit(lhs[i], &rnull)?;
                }
                i += 1;
            }
            for (k, found) in matched.into_iter().enumerate() {
                if !found {
                    emit(&lnull, rhs[start + k])?;
                }
            }
        }
    }
    for l in &lhs[i..] {
        emit(l, &rnull)?;
    }
    for r in &rhs[j..] {
        emit(&lnull, r)?;
    }
    Ok(rows)
}

pub(super) fn integer_literal(expr: &Bound) -> Option<(usize, i64)> {
    let Kind::Binary(op, a, b) = &expr.kind else {
        return None;
    };
    // The binder preserves literal widths for cross-integer operators.
    // Every signed integer uses the same i64 representation, so the
    // comparison is infallible without narrowing either operand. OID
    // casts still require the stricter same-type, plain-column check.
    let signed = |ty| matches!(ty, Type::Int2 | Type::Int4 | Type::Int8);
    if op != "=" || !(signed(a.ty) && signed(b.ty) || a.ty == Type::Oid && b.ty == Type::Oid) {
        return None;
    }
    for (x, y) in [(a, b), (b, a)] {
        // Resolved regclass constants already carry their OID. The implicit
        // relabel to OID cannot repeat name lookup or raise narrowing errors.
        if x.ty == Type::Oid
            && let Kind::Column(i) = x.kind
            && let Kind::Cast(value, ..) = &y.kind
            && value.ty == Type::Regclass
            && let Kind::Literal(Value::Relation(oid)) = value.kind
        {
            return Some((i, i64::from(oid)));
        }
        if let (Some(i), Kind::Literal(Value::Integer(n))) = (integer_column(x), &y.kind) {
            if x.ty != Type::Oid || matches!(x.kind, Kind::Column(_)) {
                return Some((i, *n));
            }
        }
    }
    None
}

// Only infallible comparisons can be deferred past an equality probe.
fn integer_comparison(term: &Bound) -> bool {
    let Kind::Binary(op, a, b) = &term.kind else {
        return false;
    };
    matches!(op.as_str(), "<>" | "!=" | "<" | ">" | "<=" | ">=")
        && a.ty == b.ty
        && matches!(a.ty, Type::Int2 | Type::Int4 | Type::Int8 | Type::Oid)
        && integer_column(a).is_some()
        && integer_column(b).is_some()
}

// Only pass over infallible comparisons. A different term must be
// evaluated in its original position even when a later key would fail.
// The flag records whether other terms follow the key.
pub(super) fn comma_key(filter: &Bound) -> Option<(&Bound, bool)> {
    if let Kind::Binary(op, a, b) = &filter.kind {
        if op == "and" {
            return comma_key(a)
                .map(|(key, _)| (key, true))
                .or_else(|| comma_key(b));
        }
    }
    (!integer_comparison(filter) && integer_literal(filter).is_none()).then_some((filter, false))
}

// Attach simple integer predicates as soon as their operands are available.
// Preserve source order, original slots and the final WHERE recheck.
pub(super) fn plan_chain(plan: &mut PreparedSelect<'_>) {
    fn collect<'a>(e: &'a Bound, terms: &mut Vec<&'a Bound>) {
        if let Kind::Binary(op, a, b) = &e.kind {
            if op == "and" {
                collect(a, terms);
                collect(b, terms);
                return;
            }
        }
        terms.push(e);
    }
    let Some(filter) = &plan.filter else { return };
    let mut terms = Vec::new();
    collect(filter, &mut terms);
    if terms.iter().any(|t| {
        integer_literal(t).is_none()
            && !integer_comparison(t)
            && !(1..plan.plans.len()).any(|i| {
                equality_pair(t, plan.plans[..i].iter().map(|p| p.columns.len()).sum()).is_some()
            })
    }) {
        return;
    }
    let mut width = plan.plans[0].columns.len();
    let mut joins = Vec::new();
    for source in &plan.plans[1..] {
        let next = width + source.columns.len();
        let mut keys = terms
            .iter()
            .copied()
            .filter(|e| equality_pair(e, width).is_some_and(|(_, i)| i < source.columns.len()));
        let condition = if let Some(key) = keys.next() {
            if let Some(other) = keys.next() {
                Bound {
                    ty: Type::Bool,
                    label: "?column?".into(),
                    kind: Kind::Binary(
                        "and".into(),
                        Box::new(key.clone()),
                        Box::new(other.clone()),
                    ),
                }
            } else {
                key.clone()
            }
        } else if let Some(key) = terms
            .iter()
            .copied()
            .find(|e| integer_literal(e).is_some_and(|(i, _)| i < width))
        {
            key.clone()
        } else {
            return;
        };
        joins.push(condition);
        width = next;
    }
    let mut sources = std::mem::take(&mut plan.plans).into_iter();
    let mut left = sources.next().unwrap();
    for (right, on) in sources.zip(joins) {
        let columns = left.columns.iter().chain(&right.columns).cloned().collect();
        left = SourcePlan {
            columns,
            kind: SourceKind::Join(Box::new(left), Box::new(right), on, JoinType::Inner),
        };
    }
    plan.plans.push(left);
}

// Refine broad key buckets before materializing the joined rows. Walk only
// the infallible prefix of the WHERE clause. Never prune on nullable keys.
pub(super) fn secondary_key<'a>(
    filter: &'a Bound,
    width: usize,
    l: usize,
    r: usize,
    left: &[Vec<Value>],
    right: &[Vec<Value>],
) -> Option<&'a Bound> {
    fn collect<'a>(term: &'a Bound, width: usize, keys: &mut Vec<&'a Bound>) -> bool {
        let Kind::Binary(op, a, b) = &term.kind else {
            return false;
        };
        if op == "and" {
            return collect(a, width, keys) && collect(b, width, keys);
        }
        if probe_pair(term, width).is_some() {
            keys.push(term);
            return true;
        }
        integer_comparison(term)
            || (op == "="
                && a.ty == Type::Char
                && b.ty == Type::Char
                && matches!(a.kind, Kind::Column(_))
                && matches!(b.kind, Kind::Column(_)))
    }
    let mut keys = Vec::new();
    collect(filter, width, &mut keys);
    keys.into_iter().find(|term| {
        equality_pair(term, width).is_some_and(|(i, j)| {
            (i, j) != (l, r)
                && left.iter().all(|row| row[i] != Value::Null)
                && right.iter().all(|row| row[j] != Value::Null)
        })
    })
}

// A literal filter on the left input of a simple equijoin can be evaluated
// before expanding the final buckets. Keep the ordinary WHERE recheck.
pub(super) fn restrict_join(
    plan: &SourcePlan<'_>,
    filter: &Bound,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Option<Vec<Vec<Value>>>> {
    let SourceKind::Join(left, right, on, JoinType::Inner) = &plan.kind else {
        return Ok(None);
    };
    let SourceKind::Table(table, _) = &right.kind else {
        return Ok(None);
    };
    let width = left.columns.len();
    if probe_pair(on, width).is_none() {
        return Ok(None);
    }
    let local = |e: &Bound| {
        matches!(e.ty, Type::Text | Type::Name) && matches!(e.kind,Kind::Column(i) if i<width)
    };
    let literal = |e: &Bound| {
        matches!(e.ty, Type::Text | Type::Name) && matches!(e.kind, Kind::Literal(Value::Text(_)))
    };
    let eligible = match &filter.kind {
        Kind::Binary(op, a, b) => op == "=" && local(a) && literal(b),
        Kind::In(p) => local(&p.left) && p.groups.iter().flat_map(|g| &g.values).all(literal),
        _ => false,
    };
    if !eligible {
        return Ok(None);
    }
    let rows = source_rows(left, 1, parameters, context)?;
    let mut selected = Vec::new();
    for row in rows {
        if bind::evaluate(filter, &row, parameters, context)? == Value::Bool(true) {
            selected.push(row);
        }
    }
    join_rows(selected, &table.rows, Some(on), parameters, None, context).map(Some)
}
