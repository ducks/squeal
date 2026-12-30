use super::*;

// Keep only row positions during planning and probing. Sorting those positions
// restores nested-loop order before the caller evaluates the complete WHERE.
const INPUTS: usize = 8;
type Slot = (usize, usize);

fn prefix(e: &Bound, ranges: &[std::ops::Range<usize>], keys: &mut Vec<(Slot, Slot)>) -> bool {
    let Kind::Binary(op, a, b) = &e.kind else {
        return false;
    };
    if op == "and" {
        return prefix(a, ranges, keys) && prefix(b, ranges, keys);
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
    context: EvaluationContext,
) -> Result<Option<Vec<Vec<Value>>>> {
    let Some(filter) = filter else {
        return Ok(None);
    };
    if !(3..=INPUTS).contains(&plans.len()) {
        return Ok(None);
    }
    let mut tables = Vec::new();
    let mut ranges = Vec::new();
    let mut width = 0;
    let mut product = 1usize;
    for plan in plans {
        let SourceKind::Table(table, _) = &plan.kind else {
            return Ok(None);
        };
        if table.rows.is_empty() || table.rows.len() > MAX_ROWS {
            return Ok(None);
        }
        product = product.saturating_mul(table.rows.len());
        tables.push(&table.rows);
        ranges.push(width..width + plan.columns.len());
        width += plan.columns.len();
    }
    if product <= MAX_ROWS {
        return Ok(None);
    }
    let mut keys = Vec::new();
    prefix(filter, &ranges, &mut keys);
    // UNKNOWN AND a fallible expression still evaluates the expression.
    // Only prune on keys that cannot produce UNKNOWN.
    keys.retain(|&(x, y)| {
        [x, y].into_iter().all(|(i, c)| {
            tables[i]
                .iter()
                .all(|r| JoinKey(c, None).extract(r).is_some())
        })
    });
    if keys.is_empty() {
        return Ok(None);
    }
    let mut used = [false; INPUTS];
    let mut positions = vec![[0usize; INPUTS]];
    for _ in plans {
        let (i, key) = (0..tables.len())
            .filter(|&i| !used[i])
            .map(|i| {
                let key = keys
                    .iter()
                    .copied()
                    .find(|&((l, _), (r, _))| used[l] && r == i);
                (i, key)
            })
            .min_by_key(|(i, key)| (key.is_none(), tables[*i].len()))
            .unwrap();
        let rows = tables[i];
        let mut buckets = BTreeMap::<_, Vec<usize>>::new();
        if let Some((_, (_, c))) = key {
            for (n, row) in rows.iter().enumerate() {
                buckets
                    .entry(JoinKey(c, None).extract(row))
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
                let probe = JoinKey(c, None).extract(&tables[j][pos[j]]);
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
