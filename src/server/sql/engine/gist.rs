// Native packed R-tree for point, box and range GiST predicates. Metadata is durable, the
// searchable tree is derived from the same immutable row snapshot as the scan.
use super::*;
use crate::sql::discovery::Kind::{Box as BoxType, Circle, Point, Polygon};
use crate::sql::geometry::spatial::{self, POINT};
use std::sync::{Arc, OnceLock};

mod distance_queue;
mod exclusion;
pub(super) mod expression;
mod multi;
mod nearest;
mod network;
mod options;
mod radix;
pub(super) mod range;
pub(super) use exclusion::exclude;
mod signatures;
mod space;
const FANOUT: usize = 16;
type Rect = [[f64; 2]; 2];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) alias: Option<u32>,
    pub(super) name: String,
    pub(super) column: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) additional: Vec<usize>,
    #[serde(skip)]
    other: OnceLock<Arc<Vec<Definition>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) range_offset: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) circle_radius: Option<crate::sql::float8::Float8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) include: Vec<usize>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) exclusion: bool,
    // An equality search on column is followed by an overlap recheck on this key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) overlap: Option<usize>,
    #[serde(skip)]
    tree: OnceLock<Arc<Tree>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) partitioned: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) kd_points: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) fillfactor: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    buffering: Option<options::Buffering>,
    #[serde(skip)]
    space: OnceLock<Arc<space::Partition>>,
    #[serde(skip)]
    text: OnceLock<Arc<Vec<(String, usize)>>>,
    #[serde(skip)]
    network: OnceLock<Arc<network::Network>>,
    #[serde(skip)]
    numeric: OnceLock<Arc<range::Numeric>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lengths: Vec<Option<u16>>,
    #[serde(skip)]
    signatures: OnceLock<Arc<Vec<u8>>>,
}

enum Payload {
    Null,
    Integer(i64),
    Float(crate::sql::float8::Float8),
    Region(Rect),
}
impl Payload {
    fn append(payload: &mut Vec<Self>, row: &[Value], include: &[usize]) -> Result<()> {
        for &i in include {
            payload.push(match row.get(i) {
                Some(Value::Null) => Self::Null,
                Some(Value::Integer(n)) => Self::Integer(*n),
                Some(Value::Float8(n)) => Self::Float(*n),
                Some(v @ Value::Scalar(BoxType, _)) => {
                    Self::Region(crate::sql::geometry::polygon::bounds(v)?)
                }
                _ => return Err(limit("invalid spatial payload")),
            });
        }
        Ok(())
    }
}
impl Definition {
    fn covered_row(&self, width: usize, key: Rect, payload: &[Payload], pos: usize) -> Vec<Value> {
        let mut row = vec![Value::Null; width];
        row[self.column] = crate::sql::geometry::box_value(key);
        self.include_values(&mut row, payload, pos);
        row
    }
    fn include_values(&self, row: &mut [Value], payload: &[Payload], pos: usize) {
        for (j, &i) in self.include.iter().enumerate() {
            row[i] = match payload[pos * self.include.len() + j] {
                Payload::Null => Value::Null,
                Payload::Integer(n) => Value::Integer(n),
                Payload::Float(n) => Value::Float8(n),
                Payload::Region(rect) => crate::sql::geometry::box_value(rect),
            };
        }
    }
}

struct Tree {
    fanout: usize,
    slots: Vec<usize>,
    nulls: Vec<usize>,
    levels: Vec<Vec<Rect>>,
    keys: Vec<Rect>,
    payload: Vec<Payload>,
}

fn union(rects: impl Iterator<Item = Rect>) -> Rect {
    let mut bounds = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for [lo, hi] in rects {
        for i in 0..2 {
            if lo[i].is_nan() || hi[i].is_nan() {
                bounds[0][i] = f64::NEG_INFINITY;
                bounds[1][i] = f64::INFINITY;
            } else {
                bounds[0][i] = bounds[0][i].min(lo[i]);
                bounds[1][i] = bounds[1][i].max(hi[i]);
            }
        }
    }
    bounds
}

impl Tree {
    fn build(
        table: &Table,
        column: usize,
        include: &[usize],
        fanout: usize,
        buffered: bool,
    ) -> Result<Self> {
        let mut entries = Vec::new();
        let mut nulls = Vec::new();
        let size =
            if include.is_empty() && !matches!(table.columns[column].ty, POINT | spatial::BOX) {
                0
            } else {
                table.rows.len()
            };
        let mut keys = Vec::with_capacity(size);
        let mut payload = Vec::with_capacity(size * include.len());
        for (slot, row) in table.rows.iter().enumerate() {
            let key = match row.get(column) {
                Some(Value::Null) => None,
                Some(Value::Int4Range(r)) => Some(range::point(*r)),
                Some(Value::Int4MultiRange(m)) => Some(range::multi_point(m)),
                Some(v @ Value::Scalar(Point | BoxType | Circle | Polygon, _)) => {
                    Some(crate::sql::geometry::polygon::bounds(v)?)
                }
                _ => return Err(limit("invalid GiST key")),
            };
            if let Some(rect) = key {
                entries.push((rect, slot));
            } else {
                nulls.push(slot);
            }
            if size > 0 {
                keys.push(key.unwrap_or_default());
                Payload::append(&mut payload, row, include)?;
            }
        }
        let compare = |(a, x): &(Rect, usize), (b, y): &(Rect, usize)| {
            a[0][0]
                .total_cmp(&b[0][0])
                .then(a[0][1].total_cmp(&b[0][1]))
                .then(x.cmp(y))
        };
        if table.columns[column].ty == POINT && !buffered {
            entries.sort_by_cached_key(|(r, slot)| (distance_queue::morton(r[0]), *slot));
        } else if buffered {
            // Presort batches of leaf entries and merge the ordered runs.
            for batch in entries.chunks_mut(fanout * fanout) {
                batch.sort_unstable_by(compare);
            }
            entries.sort_by(compare);
        } else {
            entries.sort_unstable_by(compare);
        }
        let mut levels = Vec::new();
        let mut level = entries
            .chunks(fanout)
            .map(|chunk| union(chunk.iter().map(|(p, _)| *p)))
            .collect::<Vec<_>>();
        while level.len() > 1 {
            let parent = level
                .chunks(fanout)
                .map(|chunk| union(chunk.iter().copied()))
                .collect();
            levels.push(level);
            level = parent;
        }
        levels.push(level);
        let slots = entries.into_iter().map(|(_, slot)| slot).collect();
        Ok(Self {
            fanout,
            slots,
            nulls,
            levels,
            keys,
            payload,
        })
    }

    fn walk(
        &self,
        level: usize,
        parent: usize,
        query: &Rect,
        emit: &mut dyn FnMut(usize) -> Result<bool>,
    ) -> Result<bool> {
        let start = parent * self.fanout;
        for (offset, [lo, hi]) in self.levels[level][start..]
            .iter()
            .take(self.fanout)
            .enumerate()
        {
            if (0..2).any(|axis| hi[axis] < query[0][axis] || lo[axis] > query[1][axis]) {
                continue;
            }
            let child = start + offset;
            if level > 0 {
                if !self.walk(level - 1, child, query, emit)? {
                    return Ok(false);
                }
            } else {
                for &slot in self.slots[child * self.fanout..].iter().take(self.fanout) {
                    if !emit(slot)? {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }
}

impl Definition {
    pub(super) fn build(
        name: String,
        columns: &[usize],
        table: &Table,
        (partitioned, kd_points): (bool, bool),
        range_offset: Option<i32>,
        fillfactor: Option<u8>,
        (keys, options, lengths): (usize, Vec<(String, String)>, Vec<Option<u16>>),
    ) -> Result<Self> {
        let (&column, include) = columns
            .split_first()
            .ok_or_else(|| limit("missing spatial key"))?;
        let mut index = Self {
            alias: None,
            lengths,
            signatures: OnceLock::new(),
            buffering: None,
            other: OnceLock::new(),
            additional: if keys > 1 { include.to_vec() } else { vec![] },
            name,
            column,
            range_offset,
            circle_radius: None,
            include: if keys > 1 {
                Vec::new()
            } else {
                include.to_vec()
            },
            exclusion: false,
            overlap: None,
            tree: OnceLock::new(),
            partitioned,
            kd_points,
            fillfactor,
            space: OnceLock::new(),
            text: OnceLock::new(),
            network: OnceLock::new(),
            numeric: OnceLock::new(),
        };
        index.apply_options(options)?;
        index.validate(table)?;
        Ok(index)
    }

    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        if self.kd_points
            && (!self.partitioned
                || self.range_offset.is_some()
                || table.columns.get(self.column).map(|c| c.ty) != Some(POINT))
        {
            return Err(SqlError::new(
                "42804",
                "operator class \"kd_point_ops\" does not accept data type of index column",
            ));
        }
        if let Some(r) = self.circle_radius
            && (!r.get().is_finite()
                || r.get() < 0.
                || self.partitioned
                || self.exclusion
                || !self.additional.is_empty()
                || !self.include.is_empty()
                || self.range_offset.is_some()
                || table.columns.get(self.column).is_none_or(|c| c.ty != POINT))
        {
            return Err(limit("invalid circle expression index"));
        }
        if self.name.is_empty() || self.name.len() > 63 || self.name.contains('\0') {
            return Err(limit("invalid GiST index name"));
        }
        if self.fillfactor.is_some_and(|n| !(10..=100).contains(&n))
            || (self.buffering.is_some() || self.fillfactor.is_some() && !self.partitioned)
                && (self.partitioned
                    || !table.columns.get(self.column).is_some_and(|c| {
                        matches!(c.ty, POINT | Type::Scalar(BoxType | Polygon | Circle))
                    }))
        {
            return Err(limit("invalid spatial index options"));
        }
        self.validate_exclusion(table)?;
        if !self.lengths.is_empty()
            || table
                .columns
                .get(self.column)
                .is_some_and(|c| c.ty == Type::TsVector)
        {
            return self.validate_signatures(table);
        }
        self.validate_extra(table)?;
        if !self.partitioned
            && table
                .columns
                .get(self.column)
                .is_some_and(|c| c.ty == range::NUMERIC)
        {
            if !self.include.is_empty() || self.range_offset.is_some() || self.exclusion {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported numeric GiST definition",
                ));
            }
            if self.numeric.get().is_none() {
                let keys = range::Numeric::build(table, self.column)?;
                self.numeric.get_or_init(|| Arc::new(keys));
            }
            return Ok(());
        }
        if let Some(offset) = self.range_offset {
            if !self.partitioned
                || offset < 0
                || !self.include.is_empty()
                || table.columns.get(self.column).map(|c| c.ty) != Some(Type::Int4)
            {
                return Err(limit("invalid SP-GiST range expression"));
            }
            self.partition(table)?;
            return Ok(());
        }
        if !self.include.is_empty()
            && (self.include.len() >= 32
                || !(self.partitioned
                    && table
                        .columns
                        .get(self.column)
                        .is_some_and(|c| c.ty == POINT))
                    && table.columns.get(self.column).map(|c| c.ty) != Some(Type::Scalar(BoxType))
                || self.include.iter().any(|&i| {
                    !matches!(
                        table.columns.get(i).map(|c| c.ty),
                        Some(
                            Type::Int2
                                | Type::Int4
                                | Type::Int8
                                | Type::Float8
                                | Type::Scalar(BoxType)
                        )
                    )
                }))
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported spatial key or INCLUDE column type",
            ));
        }
        if table
            .columns
            .get(self.column)
            .is_some_and(|c| c.ty == Type::Inet)
        {
            self.network(table)?;
            return Ok(());
        }
        if self.partitioned {
            if table
                .columns
                .get(self.column)
                .is_some_and(|c| c.ty.domain_base().string_cast_type() == Type::Text)
            {
                self.radix(table)?;
                return Ok(());
            }
            if !table.columns.get(self.column).is_some_and(|c| {
                matches!(c.ty, POINT | Type::Int4Range)
                    || crate::sql::geometry::polygon::region(c.ty)
            }) {
                return Err(SqlError::new(
                    "0A000",
                    "SP-GiST requires a point, box, polygon, int4range or text key",
                ));
            }
            self.partition(table)?;
            return Ok(());
        }
        if !matches!(
            table.columns.get(self.column).map(|c| c.ty),
            Some(
                POINT
                    | Type::Scalar(BoxType | Circle | Polygon)
                    | Type::Int4Range
                    | Type::Int4MultiRange
            )
        ) {
            return Err(SqlError::new(
                "0A000",
                "GiST supports point, box, circle, polygon, int4range or int4multirange columns",
            ));
        }
        self.tree(table)?;
        Ok(())
    }

    pub(super) fn invalidate(&mut self) {
        self.tree.take();
        self.other.take();
        self.space.take();
        self.text.take();
        self.network.take();
        self.numeric.take();
        self.signatures.take();
    }

    pub(super) fn bytes(&self, rows: usize) -> usize {
        if let Some(keys) = self.signatures.get() {
            return size_of::<Self>()
                + self.name.len()
                + keys.len()
                + self.additional.len() * size_of::<usize>()
                + self.lengths.len() * size_of::<Option<u16>>();
        }
        if let Some(keys) = self.numeric.get() {
            return std::mem::size_of::<Self>() + self.name.len() + keys.bytes;
        }
        if self.network.get().is_some() {
            return self.extra_bytes(rows)
                + std::mem::size_of::<Self>()
                + self.name.len()
                + rows * 192;
        }
        if let Some(keys) = self.text.get() {
            return std::mem::size_of::<Self>()
                + self.name.len()
                + keys.capacity() * std::mem::size_of::<(String, usize)>()
                + keys.iter().map(|(key, _)| key.capacity()).sum::<usize>();
        }
        if self.partitioned {
            return std::mem::size_of::<Self>()
                + self.name.len()
                + space::Partition::bytes(rows)
                + self.include.len()
                    * (std::mem::size_of::<usize>() + rows * std::mem::size_of::<Payload>());
        }
        let mut bytes = self.extra_bytes(rows)
            + std::mem::size_of::<Self>()
            + self.name.len()
            + std::mem::size_of::<Tree>()
            + rows * std::mem::size_of::<usize>();
        if !self.include.is_empty() || self.tree.get().is_some_and(|tree| !tree.keys.is_empty()) {
            bytes += self.include.len() * std::mem::size_of::<usize>()
                + rows
                    * (std::mem::size_of::<Rect>()
                        + self.include.len() * std::mem::size_of::<Payload>());
        }
        let mut nodes = rows.div_ceil(self.fanout());
        loop {
            bytes += std::mem::size_of::<Vec<Rect>>() + nodes * std::mem::size_of::<Rect>();
            if nodes <= 1 {
                return bytes;
            }
            nodes = nodes.div_ceil(self.fanout());
        }
    }

    fn tree(&self, table: &Table) -> Result<&Tree> {
        self.tree_with_context(table, EvaluationContext::default())
    }

    fn tree_with_context(&self, table: &Table, context: EvaluationContext) -> Result<&Tree> {
        if let Some(tree) = self.tree.get() {
            return Ok(tree);
        }
        let tree = Arc::new(Tree::build(
            table,
            self.column,
            &self.include,
            self.fanout(),
            self.buffered(table.rows.len()),
        )?);
        if self.exclusion {
            self.check_exclusion(table, &tree, 0, context)?;
        }
        Ok(self.tree.get_or_init(|| tree))
    }
}

pub(super) struct Probe<'a> {
    index: &'a Definition,
    key: &'a Value,
    op: &'a str,
    distance: Option<&'a Value>,
}

impl<'a> Probe<'a> {
    pub(super) fn all_points(table: &'a Table) -> Option<Self> {
        let index = table
            .gist_indexes
            .iter()
            .find(|i| i.partitioned && table.columns[i.column].ty == POINT)?;
        Some(Self {
            index,
            op: "all",
            key: &Value::Null,
            distance: None,
        })
    }

    pub(super) fn resolve(table: &'a Table, condition: &'a Bound) -> Option<Self> {
        if let Kind::Is(arg, None, negate) = &condition.kind
            && matches!(arg.ty, POINT | spatial::BOX)
            && let Kind::Column(column) = arg.kind
        {
            let index = table
                .gist_indexes
                .iter()
                .find(|i| (!i.partitioned || arg.ty == POINT) && i.column == column)?;
            return Some(Self {
                index,
                key: &Value::Null,
                op: if *negate { "IS NOT NULL" } else { "IS NULL" },
                distance: None,
            });
        }
        let Kind::Binary(op, left, right) = &condition.kind else {
            return None;
        };
        if matches!(
            op.as_str(),
            "=" | "<" | ">" | "<=" | ">=" | "~<~" | "~>~" | "~<=~" | "~>=~" | "^@" | "starts_with"
        ) && left.ty == Type::Text
        {
            return Self::text_probe(
                table,
                left,
                right,
                if op == "starts_with" { "^@" } else { op },
            );
        }
        if op == "@>"
            && right.ty == POINT
            && let (Kind::Literal(key @ Value::Scalar(BoxType, _)), Kind::Column(column)) =
                (&left.kind, &right.kind)
        {
            let index = table.gist_indexes.iter().find(|i| i.column == *column)?;
            return Some(Self {
                index,
                key,
                op: "<@",
                distance: None,
            });
        }
        let (Kind::Column(column), Kind::Literal(key)) = (&left.kind, &right.kind) else {
            return None;
        };
        if left.ty == POINT
            && matches!(key, Value::Scalar(Point, _))
            && matches!(op.as_str(), "<<" | ">>" | "<<|" | "|>>")
        {
            let index = table.gist_indexes.iter().find(|i| i.column == *column)?;
            return Some(Self {
                index,
                key,
                op,
                distance: None,
            });
        }
        if left.ty == Type::Inet
            && matches!(op.as_str(), "<<" | "<<=")
            && matches!(key, Value::Inet(_))
        {
            let index = table
                .gist_indexes
                .iter()
                .flat_map(Definition::keys)
                .find(|i| i.column == *column)?;
            return Some(Self {
                index,
                key,
                op,
                distance: None,
            });
        }
        if (crate::sql::geometry::polygon::region(left.ty) || left.ty == Type::Scalar(Circle))
            && left.ty == right.ty
            && !matches!(key, Value::Null)
            && matches!(
                op.as_str(),
                "<<" | ">>"
                    | "&<"
                    | "&>"
                    | "&<|"
                    | "|&>"
                    | "&&"
                    | "~="
                    | "<<|"
                    | "|>>"
                    | "<@"
                    | "@>"
            )
        {
            let index = table
                .gist_indexes
                .iter()
                .flat_map(Definition::keys)
                .find(|i| {
                    (i.partitioned || matches!(op.as_str(), "<@" | "&&" | "@>"))
                        && i.column == *column
                })?;
            return Some(Self {
                index,
                key,
                op,
                distance: None,
            });
        }
        if left.ty == POINT && op == "<@" && matches!(key, Value::Scalar(Circle | Polygon, _)) {
            let index = table
                .gist_indexes
                .iter()
                .find(|i| !i.partitioned && i.column == *column)?;
            return Some(Self {
                index,
                key,
                op,
                distance: None,
            });
        }
        if !matches!(
            (op.as_str(), key),
            ("~=", Value::Scalar(Point, _)) | ("<@", Value::Scalar(BoxType, _))
        ) {
            return None;
        }
        let index = table
            .gist_indexes
            .iter()
            .flat_map(Definition::keys)
            .find(|idx| idx.column == *column)?;
        Some(Self {
            index,
            key,
            op,
            distance: None,
        })
    }
    pub(super) fn ordered(
        table: &'a Table,
        condition: Option<&'a Bound>,
        distance: &'a Bound,
    ) -> Option<Self> {
        let Kind::Binary(op, left, right) = &distance.kind else {
            return None;
        };
        let (Kind::Column(column), Kind::Literal(point @ Value::Scalar(Point, _))) =
            (&left.kind, &right.kind)
        else {
            return None;
        };
        if op != "<->" {
            return None;
        }
        let index = table
            .gist_indexes
            .iter()
            .flat_map(Definition::keys)
            .find(|i| {
                i.alias.is_none()
                    && i.column == *column
                    && (i.partitioned
                        || matches!(
                            left.ty,
                            POINT | spatial::BOX | Type::Scalar(Circle | Polygon)
                        ))
            })?;
        let mut probe = if let Some(condition) = condition {
            let p = Self::resolve(table, condition)?;
            if p.index.column != *column {
                return None;
            }
            p
        } else {
            Self {
                index,
                key: point,
                op,
                distance: None,
            }
        };
        probe.distance = Some(point);
        Some(probe)
    }

    // A single leaf cannot prune any candidates. Avoid fetching and
    // rechecking every heap row through a lossy region key in that case.
    pub(super) fn single_region_leaf(&self, table: &Table) -> bool {
        !self.index.partitioned
            && table.rows.len() <= FANOUT
            && matches!(self.key, Value::Scalar(Polygon | Circle, _))
    }
    pub(super) fn commuted(&self, condition: &Bound) -> Option<Bound> {
        let Kind::Binary(op, left, right) = &condition.kind else {
            return None;
        };
        if self.op != "<@" || op != "@>" || right.ty != POINT {
            return None;
        }
        Some(Bound {
            kind: Kind::Binary(self.op.to_owned(), right.clone(), left.clone()),
            ..condition.clone()
        })
    }
    pub(super) fn point_bitmap(&self, table: &Table) -> bool {
        table.columns[self.index.column].ty == POINT
            && self.op == "<@"
            && matches!(self.key, Value::Scalar(BoxType, _))
    }

    pub(super) fn name(&self) -> &str {
        &self.index.name
    }

    pub(super) fn scan(
        &self,
        table: &Table,
        bitmap: bool,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        if self.index.partitioned {
            if let Value::Text(key) = self.key {
                return self.text_scan(table, key, bitmap, false, emit);
            }
            return self.space_scan(table, bitmap, emit);
        }
        if table.columns[self.index.column].ty == POINT
            && matches!(self.key, Value::Scalar(Polygon | Circle, _))
        {
            return self.key_scan(table, false, emit);
        }
        if self.key == &Value::Null {
            return self.key_scan(table, false, emit);
        }
        let query = match self.key {
            Value::Scalar(Point, s) => {
                // Use a conservative envelope. The executor rechecks the exact
                // tolerance predicate on every surviving heap tuple.
                let p = spatial::coordinates(s)?;
                // For a point the two corners coincide. Lower-coordinate
                // minima and upper-coordinate maxima give the search box.
                let [min, max] = space::search_range(self.op, [p, p]);
                [[min[0], min[1]], [max[2], max[3]]]
            }
            Value::Scalar(BoxType, s) => spatial::bounds(s)?,
            Value::Scalar(Polygon | Circle, _) => crate::sql::geometry::polygon::bounds(self.key)?,
            _ => return Err(limit("invalid GiST scan key")),
        };
        let tree = self.index.tree(table)?;
        if bitmap && self.point_bitmap(table) {
            // Leaf envelopes can yield false positives. The executor checks
            // containment against the original heap row before sorting.
            let mut candidates = vec![0u64; table.rows.len().div_ceil(64)];
            tree.walk(tree.levels.len() - 1, 0, &query, &mut |slot| {
                candidates[slot / 64] |= 1u64 << (slot % 64);
                Ok(true)
            })?;
            for (word, mut bits) in candidates.into_iter().enumerate() {
                while bits != 0 {
                    let slot = word * 64 + bits.trailing_zeros() as usize;
                    if !emit(&table.rows[slot])? {
                        return Ok(());
                    }
                    bits &= bits - 1;
                }
            }
            return Ok(());
        }
        tree.walk(tree.levels.len() - 1, 0, &query, &mut |pos| {
            if self.covers(table) {
                let row =
                    self.index
                        .covered_row(table.columns.len(), tree.keys[pos], &tree.payload, pos);
                emit(&row)
            } else {
                emit(&table.rows[pos])
            }
        })?;
        Ok(())
    }
}

#[test]
fn spatial_walk_prunes_disjoint_subtrees_and_rechecks_candidates() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE t (p point)", &mut catalog).unwrap();
    run(
        "INSERT INTO t SELECT point(i,i) FROM generate_series(1,1024) i",
        &mut catalog,
    )
    .unwrap();
    run("CREATE INDEX idx ON t USING gist (p)", &mut catalog).unwrap();
    let table = &catalog.tables["t"];
    let tree = table.gist_indexes[0].tree(table).unwrap();
    let mut visited = Vec::new();
    tree.walk(tree.levels.len() - 1, 0, &[[42.0; 2]; 2], &mut |slot| {
        visited.push(slot);
        Ok(true)
    })
    .unwrap();
    assert_eq!(visited.len(), FANOUT);
    assert!(visited.contains(&41));
    assert_eq!(
        run("SELECT count(*) FROM t WHERE p ~= '(42,42)'", &mut catalog)
            .unwrap()
            .rows,
        [vec![Value::Integer(1)]]
    );
}
