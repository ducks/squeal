use super::*;

// Keep only row positions during planning and probing. Sorting those positions
// restores nested-loop order before the caller evaluates the complete WHERE.
const INPUTS: usize = 8;
type Slot = (usize, usize);

fn prefix(
    e: &Bound,
    ranges: &[std::ops::Range<usize>],
    keys: &mut Vec<(Slot, Slot)>,
    context: EvaluationContext,
) -> bool {
    let Kind::Binary(op, a, b) = &e.kind else {
        return false;
    };
    if op == "and" {
        return prefix(a, ranges, keys, context) && prefix(b, ranges, keys, context);
    }
    if op == "=" && a.ty == Type::Oid && b.ty == Type::Oid && matches!(a.kind, Kind::Column(_)) {
        if let Kind::ScalarSelect(slot) = b.kind {
            return context
                .memberships
                .is_some_and(|inputs| inputs.simple_lookup(slot));
        }
    }
    let slot = |expr: &Bound| {
        let i = integer_column(expr)?;
        let table = ranges.iter().position(|r| r.contains(&i))?;
        Some((table, i - ranges[table].start))
    };
    let (Some(x), Some(y)) = (slot(a), slot(b)) else {
        return false;
    };
    if equality_pair(e, ranges[x.0.max(y.0)].start).is_none() {
        return false;
    }
    keys.extend([(x, y), (y, x)]);
    true
}

pub(super) fn candidates(
    plans: &[SourcePlan<'_>],
    filter: Option<&Bound>,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Option<Vec<Vec<Value>>>> {
    let Some(filter) = filter else {
        return Ok(None);
    };
    if let [plan] = plans {
        return predicate::restrict_join(plan, filter, parameters, context);
    }
    if let [left, right] = plans {
        return filtered_pair(left, right, filter, parameters, context);
    }
    if !(3..=INPUTS).contains(&plans.len()) {
        return Ok(None);
    }
    let derived = matches!(plans[0].kind, SourceKind::Derived(_, false));
    let mut tables: Vec<&[Vec<Value>]> = Vec::new();
    let mut ranges = Vec::new();
    let mut width = 0;
    let mut product = 1usize;
    for (i, plan) in plans.iter().enumerate() {
        ranges.push(width..width + plan.columns.len());
        width += plan.columns.len();
        if derived && i == 0 {
            continue;
        }
        let SourceKind::Table(table, _) = &plan.kind else {
            return Ok(None);
        };
        if table.rows.is_empty() || table.rows.len() > MAX_ROWS {
            return Ok(None);
        }
        product = product.saturating_mul(table.rows.len());
        tables.push(&table.rows);
    }
    if !derived && product <= MAX_ROWS {
        return Ok(None);
    }
    let mut keys = Vec::new();
    prefix(filter, &ranges, &mut keys, context);
    if keys.is_empty() {
        return Ok(None);
    }
    // Decide eligibility before evaluating a derived input. From this point
    // the result must be consumed here, even when all its keys are nullable.
    let first;
    if derived {
        first = source_rows(&plans[0], 0, parameters, context)?;
        if first.is_empty() {
            return Ok(Some(Vec::new()));
        }
        tables.insert(0, &first);
    }
    // UNKNOWN AND a fallible expression still evaluates the expression.
    // Only prune on keys that cannot produce UNKNOWN.
    keys.retain(|&(x, y)| {
        [x, y].into_iter().all(|(i, c)| {
            tables[i]
                .iter()
                .all(|r| JoinKey(c, None).extract(r).is_some())
        })
    });
    if !derived && keys.is_empty() {
        return Ok(None);
    }
    let mut used = [false; INPUTS];
    let mut positions = vec![[0usize; INPUTS]];
    for step in 0..plans.len() {
        let (i, key) = (0..tables.len())
            .filter(|&i| !used[i] && (!derived || step != 0 || i == 0))
            .map(|i| {
                let key = keys
                    .iter()
                    .copied()
                    .find(|&((l, _), (r, _))| used[l] && r == i);
                (i, key)
            })
            .min_by_key(|(i, key)| (key.is_none(), tables[*i].len()))
            .unwrap();
        // A coarse first key (for example relation OID) can identify
        // many rows. Probe a second equality from the same pair too.
        let second = key.and_then(|((j, _), _)| {
            keys.iter().copied().find(|&pair| {
                let ((l, _), (r, _)) = pair;
                Some(pair) != key && l == j && r == i
            })
        });
        let rows = tables[i];
        let mut buckets = BTreeMap::<_, Vec<usize>>::new();
        if let Some((_, (_, c))) = key {
            for (n, row) in rows.iter().enumerate() {
                buckets
                    .entry(JoinKey(c, second.map(|(_, (_, right))| right)).extract(row))
                    .or_default()
                    .push(n);
            }
        }
        let mut next = Vec::new();
        for pos in positions {
            context.check_timeout()?;
            let mut append = |n| {
                if next.len() >= MAX_ROWS {
                    return Err(limit("cross join row limit exceeded"));
                }
                let mut pos = pos;
                pos[i] = n;
                next.push(pos);
                Ok(())
            };
            if let Some(((j, c), _)) = key {
                let probe =
                    JoinKey(c, second.map(|((_, left), _)| left)).extract(&tables[j][pos[j]]);
                if let Some(bucket) = buckets.get(&probe) {
                    for &n in bucket {
                        append(n)?;
                    }
                }
            } else {
                for n in 0..rows.len() {
                    append(n)?;
                }
            }
        }
        positions = next;
        used[i] = true;
    }
    positions.sort_unstable();
    let mut bytes = 0usize;
    let mut result = Vec::with_capacity(positions.len());
    for pos in positions {
        let mut row = Vec::with_capacity(width);
        for (table, n) in tables.iter().zip(pos) {
            for v in &table[n] {
                bytes = bytes.saturating_add(v.bytes());
                if bytes > MAX_BYTES {
                    return Err(limit("cross join memory limit exceeded"));
                }
                row.push(v.clone());
            }
        }
        result.push(row);
    }
    Ok(Some(result))
}

// Only push comparisons whose operands cannot perform work on behalf of the
// caller (such as nextval), raise a cast error or depend on the other input.
fn local_column(filter: &Bound) -> Option<usize> {
    fn column(expr: &Bound) -> Option<usize> {
        match &expr.kind {
            Kind::Column(i) => Some(*i),
            Kind::Binary(op, base, index)
                if op == "[]"
                    && base.ty == crate::sql::geometry::spatial::POINT
                    && matches!(index.kind, Kind::Literal(Value::Integer(_))) =>
            {
                column(base)
            }
            _ => None,
        }
    }
    fn constant(expr: &Bound) -> bool {
        match &expr.kind {
            Kind::Literal(_) => true,
            Kind::Cast(inner, _) if expr.ty == Type::Float8 => {
                matches!(inner.kind, Kind::Literal(Value::Integer(_)))
            }
            _ => false,
        }
    }
    let Kind::Binary(op, a, b) = &filter.kind else {
        return None;
    };
    if op == "and" {
        let i = local_column(a)?;
        return (local_column(b)? == i).then_some(i);
    }
    if !matches!(op.as_str(), "=" | "<" | ">" | "<=" | ">=")
        || ![a.ty, b.ty].iter().all(|ty| {
            matches!(
                ty,
                Type::Int2 | Type::Int4 | Type::Int8 | Type::Float8 | Type::Float4
            )
        })
    {
        return None;
    }
    if constant(b) {
        column(a)
    } else if constant(a) {
        column(b)
    } else {
        None
    }
}

fn filtered_pair(
    left: &SourcePlan<'_>,
    right: &SourcePlan<'_>,
    filter: &Bound,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Option<Vec<Vec<Value>>>> {
    let (SourceKind::Table(a, _), SourceKind::Table(b, _)) = (&left.kind, &right.kind) else {
        return Ok(None);
    };
    let Some(i) = local_column(filter) else {
        return Ok(None);
    };
    // Preserve the original candidate limit even for very selective filters.
    if a.rows.len().saturating_mul(b.rows.len()) > MAX_ROWS
        || a.rows.is_empty()
        || b.rows.is_empty()
    {
        return Ok(None);
    }
    let mut lhs = a.rows.to_vec();
    let mut rhs = b.rows.to_vec();
    let (rows, pad) = if i < left.columns.len() {
        (&mut lhs, 0)
    } else {
        (&mut rhs, left.columns.len())
    };
    let mut input = vec![Value::Null; pad];
    let mut selected = Vec::new();
    for row in std::mem::take(rows) {
        input.extend(row);
        let keep = bind::evaluate(filter, &input, parameters, context)? == Value::Bool(true);
        if keep {
            selected.push(input.split_off(pad));
        } else {
            input.truncate(pad);
        }
    }
    *rows = selected;
    // Materialize the smaller input on the inside, as for unfiltered scans.
    let reverse = lhs.len() < rhs.len();
    if reverse {
        std::mem::swap(&mut lhs, &mut rhs);
    }
    let mut result = join_rows(lhs, &rhs, None, parameters, None, context)?;
    if reverse {
        for row in &mut result {
            row.rotate_left(right.columns.len());
        }
    }
    Ok(Some(result))
}
