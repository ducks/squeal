use super::*;
use crate::sql::parser::ExprKind;

pub(super) type Tid = (u32, u16);
const PAGE: usize = 8192;
const HEADER: usize = 24;
const ITEM: usize = 4;
const MAX_TUPLE: usize = PAGE - 32; // aligned page header and one line pointer
const MAX_ITEMS: usize = (PAGE - HEADER) / (24 + ITEM);
const NEARLY_EMPTY: usize = MAX_TUPLE - (MAX_ITEMS / 8) * ITEM;

// A dense insert-only relation has deterministic locations. Keep a sparse
// directory from the first DELETE or UPDATE to preserve holes across recovery.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layout {
    #[serde(skip)]
    pub(super) headers: BTreeMap<Tid, command_ids::Header>,
    pub(super) live: Vec<Tid>,
    tail: Tid,
    // Last byte reserved by the append-only overflow heap, including page gaps.
    #[serde(default, skip_serializing_if = "is_zero")]
    overflow: usize,
    used: usize,
    // Closed pages with space intentionally left for replacements.
    // Each entry stores the last occupied line pointer and consumed bytes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    reserved: BTreeMap<u32, (u16, u16)>,
    pub(super) links: Vec<(Tid, Tid)>,
}

// Dense heaps only need the tail to advance allocation accounting after
// an append. No per-row location directory is retained for size queries.
#[derive(Clone, Copy, Default)]
pub(super) struct Tail {
    tid: Tid,
    used: usize,
}

impl Tail {
    pub(super) fn extend(self, table: &Table, start: usize) -> Self {
        let mut layout = Layout {
            tail: self.tid,
            used: self.used,
            ..Layout::default()
        };
        for row in &table.rows[start..] {
            layout.allocate(&table.columns, row, table.options.as_deref());
        }
        Self {
            tid: layout.tail,
            used: layout.used,
        }
    }

    pub(super) fn allocated(self) -> usize {
        if self.tid.1 == 0 {
            0
        } else {
            (self.tid.0 as usize + 1) * PAGE
        }
    }
}

fn align(n: usize, bytes: usize) -> usize {
    n.next_multiple_of(bytes)
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

pub(super) fn compressed_size(v: &Value) -> Option<usize> {
    let bytes = match v {
        Value::Text(s) => s.as_bytes(),
        Value::Bytes(bytes) => bytes.as_slice(),
        _ => return None,
    };
    crate::sql::pglz::compressed_size(bytes)
}

fn width(
    columns: &[Column],
    row: &[Value],
    storage: Option<&reloptions::Storage>,
    layout: &mut Layout,
) -> usize {
    let mut candidates = Vec::new();
    let mut main = Vec::new();
    let bitmap = if row.contains(&Value::Null) {
        columns.len().div_ceil(8)
    } else {
        0
    };
    let mut n = align(23 + bitmap, 8);
    for (i, (c, v)) in columns.iter().zip(row).enumerate() {
        if v == &Value::Null {
            continue;
        }
        if let (Type::Base(_), Value::Text(text)) = (c.ty, v) {
            // Plain varlena values neither pack the header nor get toasted.
            n = align(n, 4) + 4 + text.len();
            continue;
        }
        match crate::sql::base::column_size(c.ty) {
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
                let external = storage.is_some_and(|opts| opts.external.contains(&i));
                let plain = storage.is_some_and(|opts| opts.plain.contains(&i));
                if external && len > 18 {
                    candidates.push((len, i));
                }
                n = if plain {
                    align(n, 4) + 4 + len
                } else if len <= 126 {
                    n + 1 + len
                } else if storage.is_some_and(|opts| opts.main_slots.contains(&i)) {
                    let size = if len > 2000 {
                        compressed_size(v).unwrap_or(len + 4)
                    } else {
                        len + 4
                    };
                    if size > 18 {
                        main.push((size, i));
                    }
                    align(n, 4) + size
                } else if !external && len > 2000 {
                    if let Some(size) = storage
                        .filter(|opts| opts.pglz.contains(&i))
                        .and_then(|_| compressed_size(v))
                    {
                        if size + align(n, 4) <= toast::THRESHOLD {
                            align(n, 4) + size
                        } else {
                            layout.reserve_chunks(size - 4);
                            n + 18
                        }
                    } else {
                        n + 18
                    }
                } else {
                    align(n, 4) + 4 + len
                }
            }
        }
    }
    // TOAST activates above the heap threshold. Move the largest external
    // attributes first until the tuple meets the relation's target.
    if n > toast::THRESHOLD && !candidates.is_empty() {
        let target = storage.unwrap().target();
        candidates.sort_by_key(|&(len, i)| (std::cmp::Reverse(len), i));
        for (len, _) in candidates {
            if n <= target {
                break;
            }
            layout.reserve_chunks(len);
            n -= len + if len <= 126 { 1 } else { 4 } - 18;
        }
    }
    // MAIN attributes only move out of line to satisfy the hard page limit.
    if n > MAX_TUPLE {
        main.sort_by_key(|&(size, i)| (std::cmp::Reverse(size), i));
        for (size, _) in main {
            if n <= MAX_TUPLE {
                break;
            }
            layout.reserve_chunks(size - 4);
            n -= size - 18;
        }
    }
    align(n, 8)
}

impl Layout {
    fn reserve_chunks(&mut self, mut len: usize) {
        // Each chunk tuple carries the heap header, value id, sequence,
        // varlena header and a four-byte line pointer.
        while len != 0 {
            let payload = len.min(toast::THRESHOLD - 36);
            let size = align(payload + 36, 8) + 4;
            let used = self.overflow % PAGE;
            if used == 0 || used + size > PAGE {
                self.overflow = align(self.overflow, PAGE) + HEADER;
            }
            self.overflow += size;
            len -= payload;
        }
    }

    pub(super) fn overflow_bytes(&self) -> usize {
        align(self.overflow, PAGE)
    }

    pub(super) fn allocated(&self) -> usize {
        Tail {
            tid: self.tail,
            used: self.used,
        }
        .allocated()
    }

    pub(super) fn inherit_tail(&mut self, src: &Self) {
        self.overflow = self.overflow.max(src.overflow);
        for (&block, &space) in &src.reserved {
            if block < self.tail.0.max(src.tail.0) {
                let entry = self.reserved.entry(block).or_default();
                *entry = (*entry).max(space);
            }
        }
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
            + self.reserved.len() * 64
    }
    pub(super) fn allocate(
        &mut self,
        columns: &[Column],
        row: &[Value],
        storage: Option<&reloptions::Storage>,
    ) -> Tid {
        let tuple = width(columns, row, storage, self).min(MAX_TUPLE);
        self.allocate_tuple(tuple, storage)
    }

    pub(super) fn replacement(
        &mut self,
        previous: Tid,
        columns: &[Column],
        row: &[Value],
        storage: Option<&reloptions::Storage>,
    ) -> Tid {
        let tuple = width(columns, row, storage, self).min(MAX_TUPLE);
        if storage.is_some_and(|s| s.fillfactor() < 100) {
            let fits = |offset: u16, used: usize| {
                usize::from(offset) < MAX_ITEMS && used + ITEM + tuple <= PAGE - HEADER
            };
            if previous.0 == self.tail.0 && fits(self.tail.1, self.used) {
                self.tail.1 += 1;
                self.used += ITEM + tuple;
                return self.tail;
            }
            if let Some((offset, used)) = self.reserved.get_mut(&previous.0)
                && fits(*offset, usize::from(*used))
            {
                *offset += 1;
                *used += (ITEM + tuple) as u16;
                return (previous.0, *offset);
            }
        }
        self.allocate_tuple(tuple, storage)
    }

    fn allocate_tuple(&mut self, tuple: usize, storage: Option<&reloptions::Storage>) -> Tid {
        let reserve = storage.map_or(0, |o| PAGE * (100 - o.fillfactor()) / 100);
        // A large tuple can use a nearly empty page even when the requested
        // fillfactor would leave too little room for the tuple itself.
        let target = (tuple + reserve).min(NEARLY_EMPTY).max(tuple);
        if self.used != 0 && self.used + ITEM + target > PAGE - HEADER {
            if reserve > 0 && self.reserved.len() < MAX_TABLE_ROWS {
                self.reserved
                    .insert(self.tail.0, (self.tail.1, self.used as u16));
            }
            self.tail = (self.tail.0 + 1, 0);
            self.used = 0;
        }
        self.used += ITEM + tuple;
        self.tail.1 += 1;
        self.tail
    }
    pub(super) fn append(
        &mut self,
        columns: &[Column],
        rows: &[Vec<Value>],
        storage: Option<&reloptions::Storage>,
    ) {
        for row in rows {
            let tid = self.allocate(columns, row, storage);
            self.live.push(tid)
        }
    }
    pub(super) fn validate(&self, rows: usize) -> Result<()> {
        let valid = |tid: Tid| {
            tid.1 > 0
                && usize::from(tid.1) <= MAX_ITEMS
                && tid <= self.tail
                && self
                    .reserved
                    .get(&tid.0)
                    .is_none_or(|&(offset, _)| tid.1 <= offset)
        };
        let mut used = BTreeSet::new();
        if self.live.len() != rows
            || self.tail.0 >= u32::MAX - MAX_TABLE_ROWS as u32
            || self.overflow > u32::MAX as usize * PAGE
            || self.used > PAGE - HEADER
            || self.used < usize::from(self.tail.1) * 28
            || !valid(self.tail)
            || self.reserved.len() > MAX_TABLE_ROWS
            || self.reserved.iter().any(|(&block, &(offset, used))| {
                block >= self.tail.0
                    || offset == 0
                    || usize::from(offset) > MAX_ITEMS
                    || usize::from(used) > PAGE - HEADER
                    || used < offset * 28
            })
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
    pub(super) fn check_plain_width(&self, row: &[Value]) -> Result<()> {
        if self.options.as_ref().is_some_and(|o| !o.plain.is_empty()) {
            let size = width(
                &self.columns,
                row,
                self.options.as_deref(),
                &mut Layout::default(),
            );
            if size > MAX_TUPLE {
                return Err(limit(&format!(
                    "row is too big: size {size}, maximum size {MAX_TUPLE}"
                )));
            }
        }
        Ok(())
    }
    pub(super) fn plain(&self, slot: usize) -> bool {
        self.options
            .as_ref()
            .is_some_and(|o| o.plain.contains(&slot))
    }
    pub(super) fn main_storage(&self, slot: usize) -> bool {
        self.options
            .as_ref()
            .is_some_and(|o| o.main_slots.contains(&slot))
    }
    pub(super) fn external(&self, slot: usize) -> bool {
        self.options
            .as_ref()
            .is_some_and(|o| o.external.contains(&slot))
    }
    pub(super) fn tracks_storage(&self) -> bool {
        self.options.as_ref().is_some_and(|o| {
            !o.main_slots.is_empty()
                || !o.external.is_empty()
                || !o.plain.is_empty()
                || !o.pglz.is_empty()
        })
    }

    pub(super) fn layout(&self) -> std::borrow::Cow<'_, Layout> {
        if let Some(layout) = &self.heap {
            return std::borrow::Cow::Borrowed(layout);
        }
        let mut layout = Layout::default();
        layout.append(&self.columns, &self.rows, self.options.as_deref());
        std::borrow::Cow::Owned(layout)
    }
}

pub(super) fn requested(expr: &mut Expr) -> Result<bool> {
    references(expr, &["ctid", "cmin"])
}

fn references(expr: &mut Expr, columns: &[&str]) -> Result<bool> {
    let mut used = false;
    view_query::expressions(expr, &mut |e| {
        if matches!(&e.kind,ExprKind::Column(_,name) if columns.contains(&name.as_str())) {
            used = true;
        }
        Ok(())
    })?;
    Ok(used)
}

pub(super) fn needed(query: &mut Select, columns: &[&str]) -> Result<bool> {
    for item in &mut query.items {
        if let Item::Expr(expr, _) = item {
            if references(expr, columns)? {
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
        if references(expr, columns)? {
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
