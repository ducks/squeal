use super::*;
use crate::sql::parser::ExprKind;

pub(super) type Tid = (u32, u16);
const PAGE: usize = 8192;
const HEADER: usize = 24;

// A dense insert-only relation has deterministic locations. Keep a sparse
// directory from the first DELETE or UPDATE to preserve holes across recovery.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layout {
    #[serde(skip)]
    pub(super) headers: BTreeMap<Tid, command_ids::Header>,
    pub(super) live: Vec<Tid>,
    tail: Tid,
    used: usize,
    pub(super) links: Vec<(Tid, Tid)>,
}

fn align(n: usize, bytes: usize) -> usize {
    n.next_multiple_of(bytes)
}

fn width(columns: &[Column], row: &[Value]) -> usize {
    let bitmap = if row.contains(&Value::Null) {
        columns.len().div_ceil(8)
    } else {
        0
    };
    let mut n = align(23 + bitmap, 8);
    for (c, v) in columns.iter().zip(row) {
        if v == &Value::Null {
            continue;
        }
        match c.ty.size() {
            size if size > 0 => {
                let a = match size {
                    1 | 64 => 1,
                    2 | 6 => 2,
                    8 | 12 => 8,
                    _ => 4,
                };
                n = align(n, a) + size as usize;
            }
            _ => {
                let len = match v {
                    Value::Text(s) | Value::Json(s) | Value::Scalar(_, s) => s.len(),
                    Value::Bytes(bytes) => bytes.len(),
                    _ => v.bytes().saturating_sub(24),
                };
                n = if len <= 126 {
                    n + 1 + len
                } else if len > 2000 {
                    n + 18
                } else {
                    align(n, 4) + 4 + len
                }
            }
        }
    }
    (align(n, 8) + 4).min(PAGE - HEADER)
}

impl Layout {
    pub(super) fn allocated(&self) -> usize {
        if self.tail.1 == 0 {
            0
        } else {
            (self.tail.0 as usize + 1) * PAGE
        }
    }

    pub(super) fn inherit_tail(&mut self, src: &Self) {
        if src.tail > self.tail {
            self.tail = src.tail;
            self.used = src.used;
        }
    }
    pub(super) fn latest(&self, tid: Tid) -> Option<Value> {
        if tid.1 == 0 || self.tail.1 == 0 || tid.0 > self.tail.0 {
            return None;
        }
        // Link targets are allocated in insertion order, so one forward pass
        // traverses even chains interleaved with unrelated replacements.
        let mut current = tid;
        for &(from, to) in &self.links {
            if from == current {
                current = to;
            }
        }
        let (b, o) = if current == tid || self.live.contains(&current) {
            current
        } else {
            tid
        };
        Some(Value::Tid(b, o))
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.live.len() * 8
            + self.links.len() * 16
            + self.headers.len() * 64
    }
    pub(super) fn allocate(&mut self, columns: &[Column], row: &[Value]) -> Tid {
        let size = width(columns, row);
        if self.used + size > PAGE - HEADER {
            self.tail = (self.tail.0 + 1, 0);
            self.used = 0;
        }
        self.used += size;
        self.tail.1 += 1;
        self.tail
    }
    pub(super) fn append(&mut self, columns: &[Column], rows: &[Vec<Value>]) {
        for row in rows {
            let tid = self.allocate(columns, row);
            self.live.push(tid)
        }
    }
    pub(super) fn validate(&self, rows: usize) -> Result<()> {
        let valid = |tid: Tid| tid.1 > 0 && tid.1 <= 291 && tid <= self.tail;
        let mut used = BTreeSet::new();
        if self.live.len() != rows
            || self.tail.0 >= u32::MAX - MAX_TABLE_ROWS as u32
            || self.used > PAGE - HEADER
            || self.used < usize::from(self.tail.1) * 28
            || !valid(self.tail)
            || self.links.len() > MAX_TABLE_ROWS
            || self
                .live
                .iter()
                .any(|&tid| !valid(tid) || !used.insert(tid))
            || self
                .links
                .iter()
                .any(|&(a, b)| !valid(a) || !valid(b) || a >= b || !used.insert(a))
        {
            return Err(limit("invalid or oversized tuple location directory"));
        }
        Ok(())
    }
}
impl Table {
    pub(super) fn layout(&self) -> std::borrow::Cow<'_, Layout> {
        if let Some(layout) = &self.heap {
            return std::borrow::Cow::Borrowed(layout);
        }
        let mut layout = Layout::default();
        layout.append(&self.columns, &self.rows);
        std::borrow::Cow::Owned(layout)
    }
}

pub(super) fn requested(expr: &mut Expr) -> Result<bool> {
    let mut used = false;
    view_query::expressions(expr, &mut |e| {
        if matches!(&e.kind,ExprKind::Column(_,name) if name=="ctid"||name=="cmin") {
            used = true;
        }
        Ok(())
    })?;
    Ok(used)
}

pub(super) fn needed(query: &mut Select) -> Result<bool> {
    for item in &mut query.items {
        if let Item::Expr(expr, _) = item {
            if requested(expr)? {
                return Ok(true);
            }
        }
    }
    for expr in query
        .filter
        .iter_mut()
        .chain(&mut query.group_by)
        .chain(&mut query.having)
        .chain(query.order.iter_mut().map(|(expr, _)| expr))
    {
        if requested(expr)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn system_column(qualifier: Option<String>) -> Column {
    Column {
        qualifier,
        name: "ctid".into(),
        ty: crate::sql::tid::TYPE,
    }
}
pub(super) fn rows(table: &Table, count: Option<&tid_plan::Count>) -> Vec<Vec<Value>> {
    let layout = table.layout();
    let mut positions: Vec<_> = layout.live.iter().copied().enumerate().collect();
    positions.sort_unstable_by_key(|p| p.1);
    positions
        .into_iter()
        .map(|(i, (b, o))| {
            let mut row = table.rows[i].clone();
            row.push(Value::Tid(b, o));
            if let Some(cid) = table.cid((b, o)) {
                row.push(cid)
            }
            if let Some(count) = count {
                row.push(count.value((b, o)));
            }
            row
        })
        .collect()
}
