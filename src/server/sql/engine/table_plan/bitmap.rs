use super::*;
mod joint;
pub(super) mod tree;

struct Alternatives {
    op: &'static str,
    values: Vec<i64>,
}

impl Alternatives {
    fn resolve(expr: &Bound, column: usize) -> Option<Self> {
        fn add(expr: &Bound, column: usize, list: &mut Alternatives) -> Option<()> {
            let Kind::Binary(op, a, b) = &expr.kind else {
                return None;
            };
            if op == "or" {
                add(a, column, list)?;
                return add(b, column, list);
            }
            if a.ty != Type::Int4 || b.ty != Type::Int4 {
                return None;
            }
            let (n, reverse) = match (&a.kind, &b.kind) {
                (Kind::Column(i), Kind::Literal(Value::Integer(n))) if *i == column => (*n, false),
                (Kind::Literal(Value::Integer(n)), Kind::Column(i)) if *i == column => (*n, true),
                _ => return None,
            };
            let normalized = match (op.as_str(), reverse) {
                ("=", _) => "=",
                ("<", false) | (">", true) => "<",
                (">", false) | ("<", true) => ">",
                ("<=", false) | (">=", true) => "<=",
                (">=", false) | ("<=", true) => ">=",
                _ => return None,
            };
            if !list.values.is_empty() && normalized != list.op {
                return None;
            }
            list.op = normalized;
            list.values.push(n);
            Some(())
        }
        let mut list = Self {
            op: "",
            values: Vec::new(),
        };
        add(expr, column, &mut list)?;
        (list.values.len() > 1).then_some(list)
    }
    fn ranges<'a>(&self) -> Vec<(Endpoint<'a>, Endpoint<'a>)> {
        let mut values = self.values.clone();
        values.sort_unstable();
        values.dedup();
        let min = (Scalar::Min, false);
        let max = (Scalar::Null, false);
        match self.op {
            "<" | "<=" => vec![(
                min,
                (Scalar::Integer(*values.last().unwrap()), self.op == "<="),
            )],
            ">" | ">=" => vec![((Scalar::Integer(values[0]), self.op == ">"), max)],
            _ => values
                .into_iter()
                .map(|v| ((Scalar::Integer(v), false), (Scalar::Integer(v), true)))
                .collect(),
        }
    }
}

struct Leaf<'a> {
    second: Option<(&'a Bound, [i64; 2])>,
    alternatives: Option<Alternatives>,
    index: Index<'a>,
    predicate: &'a Bound,
    bounds: (Endpoint<'a>, Endpoint<'a>),
}

pub(super) struct Pair<'a> {
    leaves: [Leaf<'a>; 2],
    predicate: &'a Bound,
    union: bool,
    recheck: Option<Box<Bound>>,
    residual: Vec<&'a Bound>,
}

// One logical page covers 64 adjacent row positions. Keep a page flag even
// after its exact tuple mask no longer fits. Reserve a conservative 64 bytes
// per tree entry to account for keys, values, branches and partially full nodes.
struct Bitmap {
    exact: BTreeMap<usize, u64>,
    lossy: Vec<bool>,
    capacity: usize,
}

impl Bitmap {
    fn new(pages: usize, bytes: usize) -> Self {
        Self {
            exact: BTreeMap::new(),
            lossy: vec![false; pages],
            capacity: bytes.saturating_sub(pages) / 64,
        }
    }

    fn mark(&mut self, pos: usize) {
        let page = pos / 64;
        let full = self.exact.len() >= self.capacity;
        if full && !self.exact.contains_key(&page) {
            self.lossy[page] = true;
        } else {
            *self.exact.entry(page).or_default() |= 1u64 << (pos % 64);
        }
    }

    fn bits(&self, page: usize) -> u64 {
        if self.lossy[page] {
            u64::MAX
        } else {
            self.exact.get(&page).copied().unwrap_or(0)
        }
    }
}

impl<'a> Leaf<'a> {
    fn build(table: &'a Table, predicate: &'a Bound) -> Option<Self> {
        indexes(table).find_map(|index| {
            if !matches!(index.access, Access::Ordinary(_) | Access::Hash(_)) {
                return None;
            }
            let alternatives = if matches!(index.access, Access::Ordinary(_)) {
                Alternatives::resolve(predicate, index.column)
            } else {
                None
            };
            let bounds = if alternatives.is_none() {
                range(predicate, &index)?
            } else {
                ((Scalar::Min, false), (Scalar::Null, false))
            };
            Some(Self {
                second: None,
                alternatives,
                index,
                predicate,
                bounds,
            })
        })
    }

    fn collect(&self, rows: &rows::Rows, context: EvaluationContext) -> Result<Bitmap> {
        let mut bitmap = Bitmap::new(
            rows.len().div_ceil(64),
            context.scans.work_mem_kb as usize * 512,
        );
        if let Access::Hash(hash) = self.index.access {
            let Scalar::Hash(value) = self.bounds.0.0 else {
                unreachable!("hash equality")
            };
            for pos in hash.matches(value) {
                context.check_timeout()?;
                bitmap.mark(pos);
            }
            return Ok(bitmap);
        }
        let Access::Ordinary(entries) = self.index.access else {
            unreachable!()
        };
        if let Some((_, values)) = self.second {
            let [x, y] = values.map(Scalar::Integer);
            let key = |&i: &usize| {
                (
                    scalar(&rows[i][entries.columns[0]]),
                    scalar(&rows[i][entries.columns[1]]),
                )
            };
            let start = entries.positions.partition_point(|pos| key(pos) < (x, y));
            let end = entries.positions.partition_point(|pos| key(pos) <= (x, y));
            for &pos in &entries.positions[start..end] {
                context.check_timeout()?;
                bitmap.mark(pos)
            }
            return Ok(bitmap);
        }
        let entries = &entries.positions;
        let key = |&pos: &usize| (scalar(&rows[pos][self.index.column]), false);
        let ranges = self
            .alternatives
            .as_ref()
            .map_or_else(|| vec![self.bounds], Alternatives::ranges);
        for (lo, hi) in ranges {
            let start = entries.partition_point(|pos| key(pos) < lo);
            let end = entries.partition_point(|pos| key(pos) < hi);
            for &pos in &entries[start..end] {
                context.check_timeout()?;
                bitmap.mark(pos);
            }
        }
        Ok(bitmap)
    }
}

impl<'a> Pair<'a> {
    pub(super) fn build(table: &'a Table, predicate: &'a Bound) -> Option<Self> {
        let Kind::Binary(op, left, right) = &predicate.kind else {
            return None;
        };
        let union = match op.as_str() {
            "and" => false,
            "or" => true,
            _ => return None,
        };
        let leaves = [Leaf::build(table, left)?, Leaf::build(table, right)?];
        if !union && leaves[0].index.column == leaves[1].index.column {
            return None;
        }
        Some(Self {
            leaves,
            predicate,
            union,
            recheck: None,
            residual: Vec::new(),
        })
    }

    pub(super) fn partial(table: &'a Table, predicate: &'a Bound) -> Option<Self> {
        let (arms, shared) = match &predicate.kind {
            Kind::Binary(op, a, b) if op == "and" => {
                if matches!(&a.kind, Kind::Binary(op, ..) if op == "or") {
                    (a.as_ref(), Some(b.as_ref()))
                } else {
                    (b.as_ref(), Some(a.as_ref()))
                }
            }
            _ => (predicate, None),
        };
        let Kind::Binary(op, a, b) = &arms.kind else {
            return None;
        };
        if op != "or" {
            return None;
        }
        let combine = |op: &str, a: Bound, b: Bound| Bound {
            ty: Type::Bool,
            label: String::new(),
            kind: Kind::Binary(op.into(), Box::new(a), Box::new(b)),
        };
        let probe = |arm: &'a Bound| {
            let mut terms = Vec::new();
            clauses(arm, &mut terms);
            let proof = shared.map(|guard| combine("and", arm.clone(), guard.clone()));
            let filter = proof.as_ref().unwrap_or(arm);
            for (index, guard) in partial_indexes(table) {
                if !guard.implied_by(Some(filter)) {
                    continue;
                }
                // A guard can provide the entire OR arm. In that case
                // search the guarded index using the other conjunct.
                if let Some(key) = shared
                    && guard.implied_by(Some(arm))
                    && guard.guarantees(arm)
                    && let Some(bounds) = range(key, &index)
                {
                    let recheck = combine("and", key.clone(), arm.clone());
                    return Some((
                        Leaf {
                            second: None,
                            alternatives: None,
                            index,
                            predicate: key,
                            bounds,
                        },
                        recheck,
                    ));
                }
                for &key in &terms {
                    let Some(bounds) = range(key, &index) else {
                        continue;
                    };
                    if terms
                        .iter()
                        .any(|&term| term != key && !guard.guarantees(term))
                    {
                        continue;
                    }
                    let recheck = if guard.implied_by(Some(arm)) {
                        arm.clone()
                    } else {
                        combine("and", arm.clone(), shared?.clone())
                    };
                    return Some((
                        Leaf {
                            second: None,
                            alternatives: None,
                            index,
                            predicate: key,
                            bounds,
                        },
                        recheck,
                    ));
                }
            }
            None
        };
        let (left, x) = probe(a)?;
        let (right, y) = probe(b)?;
        let residual = shared.filter(|&key| {
            !std::ptr::eq(key, left.predicate) || !std::ptr::eq(key, right.predicate)
        });
        Some(Self {
            leaves: [left, right],
            predicate,
            union: true,
            residual: residual.into_iter().collect(),
            recheck: Some(Box::new(combine("or", x, y))),
        })
    }

    fn has_hash(&self) -> bool {
        self.leaves
            .iter()
            .any(|l| matches!(l.index.access, Access::Hash(_)))
    }

    pub(super) fn array_intersection(&self) -> bool {
        !self.union && self.leaves.iter().any(|l| l.alternatives.is_some())
    }
    // Count candidate index entries by seeking both ends, without
    // materializing tuples or constructing either bitmap at plan time.
    pub(super) fn selective_union(&self, table: &Table) -> bool {
        if !self.union
            || self.leaves[0].index.column == self.leaves[1].index.column
            || table.estimated_rows.is_none()
        {
            return false;
        }
        let mut hits = 0;
        let mut ranges = 0;
        for leaf in &self.leaves {
            let Access::Ordinary(def) = leaf.index.access else {
                return false;
            };
            let key = |&pos: &usize| (scalar(&table.rows[pos][leaf.index.column]), false);
            for (lo, hi) in leaf
                .alternatives
                .as_ref()
                .map_or_else(|| vec![leaf.bounds], Alternatives::ranges)
            {
                ranges += 1;
                let first = def.positions.partition_point(|i| key(i) < lo);
                let last = def.positions.partition_point(|i| key(i) < hi);
                hits += last.saturating_sub(first);
            }
        }
        let size = table.heap.as_ref().map_or_else(
            || table.rows.dense_allocation(table),
            |heap| heap.allocated(),
        );
        let pages = (size / 8192).max(1) as f64;
        let rows = table.rows.len() as f64;
        let hits = (hits as f64).min(rows);
        // Interpolate between random and sequential page costs as
        // coverage rises, then charge B-tree descents and tuple work.
        let touched = (2.0 * pages * hits / (2.0 * pages + hits))
            .ceil()
            .min(pages);
        let heap = touched * (4.0 - 3.0 * (touched / pages).sqrt());
        let bitmap = heap + 4.0 * f64::from(ranges) + 0.025 * hits;
        bitmap < pages + 0.015 * rows
    }
    pub(super) fn hash_union(&self) -> bool {
        self.union && self.has_hash()
    }

    pub(super) fn scan(
        &self,
        rows: &rows::Rows,
        context: EvaluationContext,
        parameters: &[Value],
        count: bool,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let a = self.leaves[0].collect(rows, context)?;
        let b = self.leaves[1].collect(rows, context)?;
        // Hash matches can collide even on exact bitmap pages. Always
        // recheck such predicates before the frozen count fast path.
        let hash = self.has_hash();
        for page in 0..a.lossy.len() {
            context.check_timeout()?;
            let mut mask = if self.union {
                a.bits(page) | b.bits(page)
            } else {
                a.bits(page) & b.bits(page)
            };
            let lossy = hash || a.lossy[page] || b.lossy[page];
            while mask != 0 {
                let pos = page * 64 + mask.trailing_zeros() as usize;
                if pos >= rows.len() {
                    break;
                }
                mask &= mask - 1;
                if !lossy && self.residual.is_empty() && count && rows.frozen() {
                    if !visit(&[])? {
                        return Ok(());
                    }
                    continue;
                }
                let row = &rows[pos];
                if (lossy || !self.residual.is_empty())
                    && bind::evaluate(self.predicate, row, parameters, context)?
                        != Value::Bool(true)
                {
                    continue;
                }
                if !visit(row)? {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    pub(super) fn explain(
        &self,
        query: &PreparedSelect<'_>,
        target: &str,
        lines: &mut Vec<String>,
        depth: usize,
    ) -> Result<()> {
        explain::node(lines, depth, &format!("Bitmap Heap Scan on {target}"));
        if self.union
            && self.recheck.is_none()
            && self.leaves.iter().any(|leaf| leaf.alternatives.is_some())
        {
            let left = explain::expression(self.leaves[0].predicate, &query.plans, false)?;
            let right = explain::expression(self.leaves[1].predicate, &query.plans, false)?;
            explain::detail(
                lines,
                depth,
                "Recheck Cond",
                &format!("({left} OR {right})"),
            );
        } else {
            explain::clauses(
                lines,
                depth,
                "Recheck Cond",
                &[self.recheck.as_deref().unwrap_or(self.predicate)],
                &query.plans,
                Some(&query.relations.enums),
            )?;
        }
        if !self.residual.is_empty() {
            explain::clauses(
                lines,
                depth,
                "Filter",
                &self.residual,
                &query.plans,
                Some(&query.relations.enums),
            )?;
        }
        explain::node(
            lines,
            depth + 1,
            if self.union { "BitmapOr" } else { "BitmapAnd" },
        );
        for leaf in &self.leaves {
            explain::node(
                lines,
                depth + 2,
                &format!("Bitmap Index Scan on {}", quote(leaf.index.name)),
            );
            if let Some(list) = &leaf.alternatives {
                let name = quote(&query.plans[0].columns[leaf.index.column].name);
                let values = list
                    .values
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                explain::detail(
                    lines,
                    depth + 2,
                    "Index Cond",
                    &format!("({name} {} ANY ('{{{values}}}'::integer[]))", list.op),
                );
                continue;
            }
            let mut keys = vec![leaf.predicate];
            if let Some((second, _)) = leaf.second {
                keys.push(second)
            }
            explain::clauses(
                lines,
                depth + 2,
                "Index Cond",
                &keys,
                &query.plans,
                Some(&query.relations.enums),
            )?;
        }
        Ok(())
    }
}

#[test]
fn full_map_retains_exact_masks_and_marks_only_new_pages_lossy() {
    let mut map = Bitmap::new(3, 67);
    for pos in [64, 2, 65, 4, 64] {
        map.mark(pos);
    }
    assert_eq!(map.bits(1), 3);
    assert_eq!(map.bits(0), u64::MAX);
    assert_eq!(map.bits(2), 0);
    assert_eq!(map.lossy, [true, false, false]);
}

#[test]
fn vacuum_proof_is_scoped_to_compacted_rows() {
    let mut rows: rows::Rows = vec![vec![Value::Integer(1)]].into();
    assert!(!rows.frozen());
    rows.compact();
    assert!(rows.frozen());
    let snapshot = rows.clone();
    rows.extend(vec![vec![Value::Integer(2)]]);
    assert!(!rows.frozen());
    assert!(snapshot.frozen());
}
