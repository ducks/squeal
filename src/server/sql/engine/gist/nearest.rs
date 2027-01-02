use super::*;
use crate::sql::float8::Float8;
use std::{cmp::Reverse, collections::BinaryHeap};

impl Probe<'_> {
    pub(in crate::sql::engine) fn can_cover(
        &self,
        table: &Table,
        query: &PreparedSelect<'_>,
        counts: bool,
    ) -> bool {
        fn available(key: usize, expr: &Bound) -> bool {
            match &expr.kind {
                Kind::Column(n) => *n == key,
                Kind::Literal(_) => true,
                Kind::Binary(op, a, b) if matches!(op.as_str(), "[]" | "<->") => {
                    available(key, a) && available(key, b)
                }
                _ => false,
            }
        }
        !self.index.partitioned
            && matches!(table.columns[self.index.column].ty, POINT | spatial::BOX)
            && (counts
                || query
                    .projections
                    .iter()
                    .all(|p| available(self.index.column, p)))
            && query.order.iter().all(|(k, _)| match k {
                crate::sql::order::Key::Expression(e) => available(self.index.column, e),
                _ => true,
            })
    }

    pub(in crate::sql::engine) fn key_scan(
        &self,
        table: &Table,
        cover: bool,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let tree = self.index.tree(table)?;
        let envelope = if table.columns[self.index.column].ty == POINT
            && matches!(self.key, Value::Scalar(Polygon | Circle, _))
        {
            Some(crate::sql::geometry::polygon::bounds(self.key)?)
        } else {
            None
        };
        let mut visit = |pos: usize, null: bool| {
            // Internal boxes can cover nonfinite points. Check each leaf
            // envelope before rechecking membership in the full region.
            if let Some(query) = envelope {
                let point = tree.keys[pos][0];
                let eps = crate::sql::geometry::EPSILON;
                if !(0..2).all(|i| point[i] + eps >= query[0][i] && point[i] - eps <= query[1][i]) {
                    return Ok(true);
                }
            }
            if !cover {
                return emit(&table.rows[pos]);
            }
            let mut row =
                self.index
                    .covered_row(table.columns.len(), tree.keys[pos], &tree.payload, pos);
            if null {
                row[self.index.column] = Value::Null;
            } else if table.columns[self.index.column].ty == POINT {
                row[self.index.column] = crate::sql::geometry::point_value(tree.keys[pos][0]);
            }
            emit(&row)
        };
        if self.op == "IS NULL" {
            for &pos in &tree.nulls {
                if !visit(pos, true)? {
                    break;
                }
            }
        } else if let Some(Value::Scalar(Point, t)) = self.distance {
            let p = spatial::coordinates(t)?;
            if !tree.nearest(p, &mut |pos| visit(pos, false))? {
                return Ok(());
            }
            if self.op == "<->" {
                for &pos in &tree.nulls {
                    if !visit(pos, true)? {
                        break;
                    }
                }
            }
        } else if self.op == "IS NOT NULL" {
            for &pos in &tree.slots {
                if !visit(pos, false)? {
                    break;
                }
            }
        } else {
            let query = match self.key {
                Value::Scalar(Point, s) => {
                    let p = spatial::coordinates(s)?;
                    let [min, max] = space::search_range(self.op, [p, p]);
                    [[min[0], min[1]], [max[2], max[3]]]
                }
                key => crate::sql::geometry::polygon::bounds(key)?,
            };
            tree.walk(tree.levels.len() - 1, 0, &query, &mut |pos| {
                visit(pos, false)
            })?;
        }
        Ok(())
    }
}

impl Tree {
    // Queue bounding boxes and leaf entries together. The closest box
    // gives a lower bound on all distances of tuples in its subtree.
    fn nearest(&self, p: [f64; 2], emit: &mut dyn FnMut(usize) -> Result<bool>) -> Result<bool> {
        let distance = |[lo, hi]: Rect| {
            let delta = |i: usize| {
                if p[i].is_nan() || lo[i].is_nan() || hi[i].is_nan() {
                    return f64::NAN;
                }
                (lo[i] - p[i]).max(p[i] - hi[i]).max(0.)
            };
            Float8::new(delta(0).hypot(delta(1)))
        };
        let mut queue = BinaryHeap::new();
        for (i, &rect) in self.levels.last().unwrap().iter().enumerate() {
            queue.push(Reverse((distance(rect), self.levels.len(), i)));
        }
        while let Some(Reverse((_, level, i))) = queue.pop() {
            if level == 0 {
                if !emit(i)? {
                    return Ok(false);
                }
            } else if level == 1 {
                for &pos in self.slots.iter().skip(i * self.fanout).take(self.fanout) {
                    queue.push(Reverse((distance(self.keys[pos]), 0, pos)));
                }
            } else {
                for (j, &rect) in self.levels[level - 2]
                    .iter()
                    .enumerate()
                    .skip(i * self.fanout)
                    .take(self.fanout)
                {
                    queue.push(Reverse((distance(rect), level - 1, j)));
                }
            }
        }
        Ok(true)
    }
}
