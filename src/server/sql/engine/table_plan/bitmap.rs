use super::*;

struct Leaf<'a> {
    index: Index<'a>,
    predicate: &'a Bound,
    bounds: (Endpoint<'a>, Endpoint<'a>),
}

pub(super) struct Pair<'a> {
    leaves: [Leaf<'a>; 2],
    predicate: &'a Bound,
    union: bool,
    recheck: Option<Box<Bound>>,
    residual: Option<&'a Bound>,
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
            let bounds = range(predicate, &index)?;
            Some(Self {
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
        let entries = &entries.positions;
        let key = |&pos: &usize| (scalar(&rows[pos][self.index.column]), false);
        let start = entries.partition_point(|pos| key(pos) < self.bounds.0);
        let end = entries.partition_point(|pos| key(pos) < self.bounds.1);
        for &pos in &entries[start..end] {
            context.check_timeout()?;
            bitmap.mark(pos);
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
            residual: None,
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
        Some(Self {
            leaves: [left, right],
            predicate,
            union: true,
            residual: shared,
            recheck: Some(Box::new(combine("or", x, y))),
        })
    }

    fn has_hash(&self) -> bool {
        self.leaves
            .iter()
            .any(|l| matches!(l.index.access, Access::Hash(_)))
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
                if !lossy && self.residual.is_none() && count && rows.frozen() {
                    if !visit(&[])? {
                        return Ok(());
                    }
                    continue;
                }
                let row = &rows[pos];
                if (lossy || self.residual.is_some())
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
        explain::clauses(
            lines,
            depth,
            "Recheck Cond",
            &[self.recheck.as_deref().unwrap_or(self.predicate)],
            &query.plans,
            Some(&query.relations.enums),
        )?;
        if let Some(filter) = self.residual {
            explain::clauses(
                lines,
                depth,
                "Filter",
                &[filter],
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
            explain::clauses(
                lines,
                depth + 2,
                "Index Cond",
                &[leaf.predicate],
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
