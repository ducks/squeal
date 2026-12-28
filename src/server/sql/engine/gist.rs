// Native packed R-tree for point GiST predicates. Metadata is durable, the
// searchable tree is derived from the same immutable row snapshot as the scan.
use super::*;
use crate::sql::discovery::Kind::{Box as BoxType, Point};
use crate::sql::geometry::spatial::{self, POINT};
use std::sync::{Arc, OnceLock};

mod radix;
mod space;
const FANOUT: usize = 16;
type Rect = [[f64; 2]; 2];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub(super) name: String,
    pub(super) column: usize,
    #[serde(skip)]
    tree: OnceLock<Arc<Tree>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) partitioned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) fillfactor: Option<u8>,
    #[serde(skip)]
    space: OnceLock<Arc<space::Partition>>,
    #[serde(skip)]
    text: OnceLock<Arc<Vec<usize>>>,
}

struct Tree {
    slots: Vec<usize>,
    levels: Vec<Vec<Rect>>,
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
    fn build(table: &Table, column: usize) -> Result<Self> {
        let mut entries = Vec::new();
        for (slot, row) in table.rows.iter().enumerate() {
            match row.get(column) {
                Some(Value::Null) => continue,
                Some(Value::Scalar(Point, text)) => {
                    entries.push((spatial::coordinates(text)?, slot))
                }
                _ => return Err(limit("invalid GiST point key")),
            }
        }
        entries.sort_unstable_by(|(a, x), (b, y)| {
            a[0].total_cmp(&b[0])
                .then(a[1].total_cmp(&b[1]))
                .then(x.cmp(y))
        });
        let mut levels = Vec::new();
        let mut level = entries
            .chunks(FANOUT)
            .map(|chunk| union(chunk.iter().map(|(p, _)| [*p, *p])))
            .collect::<Vec<_>>();
        while level.len() > 1 {
            let parent = level
                .chunks(FANOUT)
                .map(|chunk| union(chunk.iter().copied()))
                .collect();
            levels.push(level);
            level = parent;
        }
        levels.push(level);
        let slots = entries.into_iter().map(|(_, slot)| slot).collect();
        Ok(Self { slots, levels })
    }

    fn walk(
        &self,
        level: usize,
        parent: usize,
        query: &Rect,
        emit: &mut dyn FnMut(usize) -> Result<bool>,
    ) -> Result<bool> {
        let start = parent * FANOUT;
        for (offset, [lo, hi]) in self.levels[level][start..].iter().take(FANOUT).enumerate() {
            if (0..2).any(|axis| hi[axis] < query[0][axis] || lo[axis] > query[1][axis]) {
                continue;
            }
            let child = start + offset;
            if level > 0 {
                if !self.walk(level - 1, child, query, emit)? {
                    return Ok(false);
                }
            } else {
                for &slot in self.slots[child * FANOUT..].iter().take(FANOUT) {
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
        partitioned: bool,
        fillfactor: Option<u8>,
    ) -> Result<Self> {
        let &[column] = columns else {
            return Err(SqlError::new("0A000", "spatial indexes require one column"));
        };
        let index = Self {
            name,
            column,
            tree: OnceLock::new(),
            partitioned,
            fillfactor,
            space: OnceLock::new(),
            text: OnceLock::new(),
        };
        index.validate(table)?;
        Ok(index)
    }

    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        if self.name.is_empty() || self.name.len() > 63 || self.name.contains('\0') {
            return Err(limit("invalid GiST index name"));
        }
        if self
            .fillfactor
            .is_some_and(|n| !self.partitioned || !(10..=100).contains(&n))
        {
            return Err(limit("invalid SP-GiST fillfactor"));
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
            if !table
                .columns
                .get(self.column)
                .is_some_and(|c| c.ty == POINT || crate::sql::geometry::polygon::region(c.ty))
            {
                return Err(SqlError::new(
                    "0A000",
                    "SP-GiST requires a point, box, polygon or text key",
                ));
            }
            self.partition(table)?;
            return Ok(());
        }
        if table.columns.get(self.column).map(|c| c.ty) != Some(POINT) {
            return Err(SqlError::new("0A000", "GiST supports only point columns"));
        }
        self.tree(table)?;
        Ok(())
    }

    pub(super) fn invalidate(&mut self) {
        self.tree.take();
        self.space.take();
        self.text.take();
    }

    pub(super) fn bytes(&self, rows: usize) -> usize {
        if self.partitioned {
            return std::mem::size_of::<Self>() + self.name.len() + space::Partition::bytes(rows);
        }
        let mut bytes = std::mem::size_of::<Self>()
            + self.name.len()
            + std::mem::size_of::<Tree>()
            + rows * std::mem::size_of::<usize>();
        let mut nodes = rows.div_ceil(FANOUT);
        loop {
            bytes += std::mem::size_of::<Vec<Rect>>() + nodes * std::mem::size_of::<Rect>();
            if nodes <= 1 {
                return bytes;
            }
            nodes = nodes.div_ceil(FANOUT);
        }
    }

    fn tree(&self, table: &Table) -> Result<&Tree> {
        if let Some(tree) = self.tree.get() {
            return Ok(tree);
        }
        let tree = Arc::new(Tree::build(table, self.column)?);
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
    pub(super) fn resolve(table: &'a Table, condition: &'a Bound) -> Option<Self> {
        let Kind::Binary(op, left, right) = &condition.kind else {
            return None;
        };
        if op == "=" && left.ty == Type::Text {
            return Self::text_probe(table, left, right);
        }
        let (Kind::Column(column), Kind::Literal(key)) = (&left.kind, &right.kind) else {
            return None;
        };
        if crate::sql::geometry::polygon::region(left.ty)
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
                .find(|i| i.partitioned && i.column == *column)?;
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
        let index = table
            .gist_indexes
            .iter()
            .find(|i| i.partitioned && i.column == *column)?;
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
                return self.text_scan(table, key, bitmap, emit);
            }
            return self.space_scan(table, bitmap, emit);
        }
        let query = match self.key {
            Value::Scalar(Point, s) => {
                // Use a conservative envelope. The executor rechecks the exact
                // tolerance predicate on every surviving heap tuple.
                let p = spatial::coordinates(s)?;
                let eps = crate::sql::geometry::EPSILON * 2.0;
                [p.map(|x| x - eps), p.map(|x| x + eps)]
            }
            Value::Scalar(BoxType, s) => spatial::bounds(s)?,
            _ => return Err(limit("invalid GiST scan key")),
        };
        let tree = self.index.tree(table)?;
        tree.walk(tree.levels.len() - 1, 0, &query, &mut |pos| {
            emit(&table.rows[pos])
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
