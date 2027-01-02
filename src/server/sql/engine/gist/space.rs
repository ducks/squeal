// Partition the four box coordinates in turn using a balanced k-d tree.
// Polygon keys use their envelope and always need a heap recheck.
use super::*;
use crate::sql::geometry::polygon;
type Entry = (Rect, usize);
const LEAF: usize = 16;

pub(super) struct Partition {
    entries: Vec<Entry>,
    nulls: Vec<usize>,
    payload: Vec<Payload>,
}

fn axis(rect: &Rect, d: usize) -> f64 {
    rect[d / 2][d % 2]
}
fn divide(entries: &mut [Entry], d: usize, leaf: usize) {
    if entries.len() <= leaf {
        return;
    }
    let mid = entries.len() / 2;
    entries.select_nth_unstable_by(mid, |(a, i), (b, j)| {
        axis(a, d).total_cmp(&axis(b, d)).then(i.cmp(j))
    });
    let (left, right) = entries.split_at_mut(mid);
    divide(left, (d + 1) % 4, leaf);
    divide(&mut right[1..], (d + 1) % 4, leaf);
}

pub(super) fn search_range(op: &str, [lo, hi]: Rect) -> [[f64; 4]; 2] {
    let mut min = [f64::NEG_INFINITY; 4];
    let mut max = [f64::INFINITY; 4];
    match op {
        "<<" => max[2] = lo[0],
        ">>" => min[0] = hi[0],
        "&<" => max[2] = hi[0],
        "&>" => min[0] = lo[0],
        "<<|" => max[3] = lo[1],
        "|>>" => min[1] = hi[1],
        "&<|" => max[3] = hi[1],
        "|&>" => min[1] = lo[1],
        "<@" => {
            min[..2].copy_from_slice(&lo);
            max[2..].copy_from_slice(&hi);
        }
        "@>" => {
            max[..2].copy_from_slice(&lo);
            min[2..].copy_from_slice(&hi);
        }
        "&&" => {
            max[..2].copy_from_slice(&hi);
            min[2..].copy_from_slice(&lo);
        }
        "~=" => {
            let epsilon = 2. * crate::sql::geometry::EPSILON;
            let key = [lo[0], lo[1], hi[0], hi[1]];
            min = key.map(|v| v - epsilon);
            max = key.map(|v| v + epsilon);
        }
        _ => unreachable!(),
    }
    [min, max]
}
fn walk(
    entries: &[Entry],
    d: usize,
    leaf: usize,
    range: &[[f64; 4]; 2],
    emit: &mut impl FnMut(&Entry),
) {
    if entries.len() <= leaf {
        entries.iter().for_each(emit);
        return;
    }
    let mid = entries.len() / 2;
    let pivot = &entries[mid];
    let split = axis(&pivot.0, d);
    let next = (d + 1) % 4;
    if split >= range[0][d] {
        walk(&entries[..mid], next, leaf, range, emit);
    }
    emit(pivot);
    if split <= range[1][d] {
        walk(&entries[mid + 1..], next, leaf, range, emit);
    }
}

impl Partition {
    pub(super) fn range_entries(&self, leaf: usize, query: Rect) -> Vec<([f64; 2], usize)> {
        let bounds = query.map(|[x, y]| [x, y, x, y]);
        let mut slots = Vec::new();
        walk(&self.entries, 0, leaf, &bounds, &mut |&(rect, slot)| {
            if (0..2).all(|i| (query[0][i]..=query[1][i]).contains(&rect[0][i])) {
                slots.push((rect[0], slot));
            }
        });
        slots
    }

    pub(super) fn bytes(rows: usize) -> usize {
        std::mem::size_of::<Self>()
            + rows * (std::mem::size_of::<Entry>() + std::mem::size_of::<usize>())
    }
}
impl Definition {
    // Ordered keys are evaluated independently. A NULL target makes
    // just that distance NULL, so the next key can still resolve ties.
    pub(in crate::sql::engine) fn distance_pair(
        &self,
        table: &Table,
        targets: [Value; 2],
        context: EvaluationContext,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let partition = self.partition(table)?;
        let mut positions = Vec::with_capacity(partition.entries.len());
        for &(bounds, slot) in &partition.entries {
            context.check_timeout()?;
            let point = crate::sql::geometry::point_value(bounds[0]);
            let distance = |target: &Value| spatial::evaluate("<->", point.clone(), target.clone());
            positions.push((distance(&targets[0])?, distance(&targets[1])?, slot));
        }
        positions.sort_unstable_by(|a, b| {
            crate::sql::order::compare(&a.0, &b.0)
                .then_with(|| crate::sql::order::compare(&a.1, &b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        for (_, _, slot) in positions {
            if !emit(&table.rows[slot])? {
                return Ok(());
            }
        }
        if partition.entries.len() < table.rows.len() {
            for row in table.rows.iter() {
                if row[self.column] == Value::Null && !emit(row)? {
                    break;
                }
            }
        }
        Ok(())
    }

    pub(super) fn leaf_capacity(&self) -> usize {
        (LEAF * usize::from(self.fillfactor.unwrap_or(80)) / 100).max(1)
    }
    pub(super) fn partition(&self, table: &Table) -> Result<&Partition> {
        if let Some(p) = self.space.get() {
            return Ok(p);
        }
        let mut entries = Vec::with_capacity(table.rows.len());
        let mut nulls = Vec::new();
        let mut payload = Vec::with_capacity(table.rows.len() * self.include.len());
        for (slot, row) in table.rows.iter().enumerate() {
            Payload::append(&mut payload, row, &self.include)?;
            let key = row
                .get(self.column)
                .ok_or_else(|| limit("invalid spatial key"))?;
            if let Some(offset) = self.range_offset {
                entries.push((range::point(range::expression_value(key, offset)?), slot));
            } else if *key != Value::Null {
                let bounds = match key {
                    Value::Int4Range(r) => range::point(*r),
                    _ => polygon::bounds(key)?,
                };
                if bounds.iter().flatten().any(|x| x.is_nan()) {
                    return Err(SqlError::new(
                        "0A000",
                        "SP-GiST does not support NaN bounds",
                    ));
                }
                entries.push((bounds, slot));
            } else if table.columns[self.column].ty == POINT {
                nulls.push(slot);
            }
        }
        // Point envelopes repeat the two coordinates. Starting at the
        // vertical axis alternates Y and X for kd_point_ops.
        divide(
            &mut entries,
            usize::from(self.kd_points),
            self.leaf_capacity(),
        );
        Ok(self.space.get_or_init(|| {
            Arc::new(Partition {
                entries,
                payload,
                nulls,
            })
        }))
    }
}

impl Probe<'_> {
    pub(in crate::sql::engine) fn partitioned(&self) -> bool {
        self.index.partitioned
    }
    pub(in crate::sql::engine) fn covers(&self, table: &Table) -> bool {
        if !self.index.partitioned {
            return !self.index.include.is_empty()
                && (0..table.columns.len())
                    .all(|i| self.index.column == i || self.index.include.contains(&i));
        }
        self.index.partitioned
            && (0..table.columns.len())
                .all(|i| self.index.column == i || self.index.include.contains(&i))
            && table.columns[self.index.column].ty == Type::Scalar(BoxType)
            && self.distance.is_none()
    }

    pub(in crate::sql::engine) fn partitioned_point(&self, table: &Table) -> bool {
        self.index.partitioned && table.columns[self.index.column].ty == POINT
    }

    pub(in crate::sql::engine) fn point_scan(
        &self,
        table: &Table,
        bitmap: bool,
        cover: bool,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let p = self.index.partition(table)?;
        let mut candidates = Vec::new();
        if matches!(self.op, "all" | "IS NULL" | "<->") {
            candidates.extend(p.nulls.iter().map(|&slot| (slot, None)));
        }
        if matches!(self.op, "all" | "IS NOT NULL" | "<->") {
            candidates.extend(p.entries.iter().map(|&(key, slot)| (slot, Some(key[0]))));
        } else if self.op != "IS NULL" {
            let bounds = polygon::bounds(self.key)?;
            walk(
                &p.entries,
                usize::from(self.index.kd_points),
                self.index.leaf_capacity(),
                &search_range(self.op, bounds),
                &mut |&(rect, slot)| {
                    if polygon::relation(self.op, rect, bounds) {
                        candidates.push((slot, Some(rect[0])));
                    }
                },
            );
        }
        if let Some(target) = self.distance {
            let mut ranked = Vec::with_capacity(candidates.len());
            for (slot, point) in candidates.drain(..) {
                let distance = match point {
                    Some(key) => spatial::evaluate(
                        "<->",
                        crate::sql::geometry::point_value(key),
                        target.clone(),
                    )?,
                    None => Value::Null,
                };
                ranked.push((distance, slot, point));
            }
            ranked.sort_unstable_by(|a, b| {
                crate::sql::order::compare(&a.0, &b.0).then_with(|| a.1.cmp(&b.1))
            });
            candidates.extend(ranked.into_iter().map(|(_, slot, point)| (slot, point)));
        } else if bitmap {
            candidates.sort_unstable_by_key(|(slot, _)| *slot);
        }
        let mut row = vec![Value::Null; table.columns.len()];
        for (slot, point) in candidates {
            if cover {
                row[self.index.column] =
                    point.map_or(Value::Null, crate::sql::geometry::point_value);
                self.index.include_values(&mut row, &p.payload, slot);
                if !emit(&row)? {
                    break;
                }
            } else if !emit(&table.rows[slot])? {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn space_scan(
        &self,
        table: &Table,
        bitmap: bool,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let p = self.index.partition(table)?;
        let mut slots = Vec::new();
        if self.op == "<->" {
            slots.extend(p.entries.iter().map(|entry| entry.1));
        } else {
            let bounds = polygon::bounds(self.key)?;
            let range = search_range(self.op, bounds);
            if !bitmap && self.covers(table) {
                let mut matches = Vec::new();
                walk(
                    &p.entries,
                    0,
                    self.index.leaf_capacity(),
                    &range,
                    &mut |&(key, slot)| {
                        if polygon::relation(self.op, key, bounds) {
                            matches.push((slot, key));
                        }
                    },
                );
                matches.sort_unstable_by_key(|item| item.0);
                for (slot, key) in matches {
                    let row = self
                        .index
                        .covered_row(table.columns.len(), key, &p.payload, slot);
                    if !emit(&row)? {
                        break;
                    }
                }
                return Ok(());
            }
            let mut bits = if bitmap {
                vec![false; table.rows.len()]
            } else {
                Vec::new()
            };

            walk(
                &p.entries,
                usize::from(self.index.kd_points),
                self.index.leaf_capacity(),
                &range,
                &mut |&(key, slot)| {
                    if polygon::relation(self.op, key, bounds) {
                        if bitmap {
                            bits[slot] = true;
                        } else {
                            slots.push(slot);
                        }
                    }
                },
            );
            if bitmap {
                slots.extend(
                    bits.into_iter()
                        .enumerate()
                        .filter_map(|(slot, set)| set.then_some(slot)),
                );
            } else {
                slots.sort_unstable();
            }
        }
        if let Some(key) = self.distance {
            // Exact reordering of lossy polygon envelope candidates. Null
            // entries omitted from the partition come last on an open scan.
            let mut ranked = Vec::with_capacity(slots.len());
            for slot in slots.drain(..) {
                let distance = polygon::evaluate(
                    "<->",
                    table.rows[slot][self.index.column].clone(),
                    key.clone(),
                )?;
                ranked.push((distance, slot));
            }
            ranked.sort_unstable();
            slots.extend(ranked.into_iter().map(|(_, slot)| slot));
            if self.op == "<->" {
                slots.extend(table.rows.iter().enumerate().filter_map(|(slot, row)| {
                    matches!(row[self.index.column], Value::Null).then_some(slot)
                }));
            }
        }
        for slot in slots {
            if !emit(&table.rows[slot])? {
                break;
            }
        }
        Ok(())
    }
}

#[test]
fn kd_walk_prunes_and_retains_duplicate_coordinates() {
    let mut entries = (0..1024)
        .map(|i| ([[i as f64; 2]; 2], i))
        .collect::<Vec<_>>();
    entries.extend([([[9.0; 2]; 2], 1024), ([[9.; 2]; 2], 1025)]);
    divide(&mut entries, 0, LEAF);
    let q = [[9.; 2]; 2];
    let mut visits = 0;
    let mut matches = 0;
    walk(&entries, 0, LEAF, &search_range("~=", q), &mut |&(r, _)| {
        visits += 1;
        if polygon::relation("~=", r, q) {
            matches += 1;
        }
    });
    assert!(visits < 128);
    assert_eq!(matches, 3);
}
