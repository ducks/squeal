use super::{
    bind::{self, Bound, Kind},
    types::*,
};
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
};

use super::discovery::Kind as Scalar;
pub(crate) const XID: Type = Type::Scalar(Scalar::Xid);
pub(crate) const XID8: Type = Type::Scalar(Scalar::Xid8);
pub(crate) const PG_SNAPSHOT: Type = Type::Scalar(Scalar::PgSnapshot);
pub(super) fn xid8(id: i64) -> Value {
    Value::Scalar(Scalar::Xid8, id.to_string())
}
pub(crate) fn number(text: &str) -> Result<u64> {
    text.parse()
        .map_err(|_| SqlError::new("XX000", "invalid internal xid8"))
}

const MAX_XIP: usize = 8192;
const HISTORY: usize = 65536;
const FIRST: i64 = 16384;

// Cache status pages for repeated pg_xact_status probes. The ordered map
// remains authoritative for history retention and snapshot upper bounds.
const PAGE: i64 = 256;
struct Recent {
    pages: std::collections::VecDeque<(i64, Box<[Option<bool>; PAGE as usize]>)>,
    hits: i64,
    reads: i64,
}
impl Recent {
    const fn new() -> Self {
        Self {
            pages: std::collections::VecDeque::new(),
            hits: 0,
            reads: 0,
        }
    }
    fn update(&mut self, id: i64, value: Option<bool>) {
        let base = id - id % PAGE;
        if let Some((_, values)) = self.pages.iter_mut().find(|p| p.0 == base) {
            values[(id - base) as usize] = value;
        }
    }
    fn lookup(&mut self, done: &BTreeMap<i64, bool>, id: i64) -> Option<bool> {
        let base = id - id % PAGE;
        let values = if let Some(index) = self.pages.iter().position(|p| p.0 == base) {
            self.hits += 1;
            self.pages.remove(index).unwrap().1
        } else {
            self.reads += 1;
            let mut page = Box::new([None; PAGE as usize]);
            for (&key, &value) in done.range(base..=base.saturating_add(PAGE - 1)) {
                page[(key - base) as usize] = Some(value);
            }
            if self.pages.len() == 8 {
                self.pages.pop_back();
            }
            page
        };
        let result = values[(id - base) as usize];
        self.pages.push_front((base, values));
        result
    }
}
pub(super) fn status_counts() -> (i64, i64) {
    let h = IDS.lock().unwrap();
    (h.recent.hits, h.recent.reads)
}
struct History {
    next: i64,
    active: std::collections::BTreeSet<i64>,
    done: BTreeMap<i64, bool>,
    recent: Recent,
}
static IDS: Mutex<History> = Mutex::new(History {
    next: FIRST,
    active: std::collections::BTreeSet::new(),
    done: BTreeMap::new(),
    recent: Recent::new(),
});

#[derive(Default, Debug)]
pub struct Transaction {
    // Unlike the transaction identity this stream is shared across all
    // transactions in one session. Rollback never rewinds an observed draw.
    pub(super) random: Option<std::sync::Arc<super::random_stream::Stream>>,
    id: OnceLock<i64>,
    local_id: OnceLock<u64>,
    pub(super) copy_progress: OnceLock<Vec<Vec<Value>>>,
    pub(super) file_roots: std::sync::Arc<crate::copy_directory::Directories>,
    pub(super) read_only: bool,
    pub(super) large: Mutex<super::large_object::Handles>,
    notices: Mutex<Vec<SqlError>>,
    copy_boundaries: Mutex<Option<Vec<usize>>>,
}
impl Transaction {
    pub(super) fn for_session(
        random: &std::sync::Arc<super::random_stream::Stream>,
        roots: &std::sync::Arc<crate::copy_directory::Directories>,
    ) -> Self {
        let mut tx = Self::default();
        tx.file_roots = roots.clone();
        tx.random = Some(std::sync::Arc::clone(random));
        tx
    }
    pub fn virtual_id(&self, session: i32) -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let local = self
            .local_id
            .get_or_init(|| NEXT.fetch_add(1, Ordering::Relaxed));
        format!("{session}/{local}")
    }
    pub fn assign(&self) -> i64 {
        *self.id.get_or_init(|| {
            let mut history = IDS.lock().unwrap();
            let id = history.next;
            history.next += 1;
            history.active.insert(id);
            id
        })
    }
    pub fn complete(&mut self, committed: bool) {
        self.local_id.take();
        if let Some(id) = self.id.take() {
            let mut h = IDS.lock().unwrap();
            h.active.remove(&id);
            h.done.insert(id, committed);
            h.recent.update(id, Some(committed));
            if h.done.len() > HISTORY {
                if let Some((old, _)) = h.done.pop_first() {
                    h.recent.update(old, None);
                }
            }
        }
    }
    pub fn start_copy_rows(&self) {
        *self.copy_boundaries.lock().unwrap() = Some(Vec::new());
    }
    pub fn finish_copy_rows(&self) -> Vec<usize> {
        self.copy_boundaries
            .lock()
            .unwrap()
            .take()
            .unwrap_or_default()
    }
    // A materialized write can emit notices before each CopyData frame.
    pub fn returning_row(&self) {
        if let Some(counts) = self.copy_boundaries.lock().unwrap().as_mut() {
            counts.push(self.notices.lock().unwrap().len());
        }
    }

    pub fn notice(&self, message: &str) -> Result<()> {
        self.emit(message, false)
    }
    pub fn info(&self, message: &str) -> Result<()> {
        self.emit(message, true)
    }
    fn emit(&self, message: &str, info: bool) -> Result<()> {
        let mut notices = self.notices.lock().unwrap();
        if notices.len() >= 128 {
            return Err(SqlError::new("54000", "too many routine notices"));
        }
        let mut notice = SqlError::new("00000", message);
        notice.info = info;
        notices.push(notice);
        Ok(())
    }
    pub fn take_notices(&self) -> Vec<SqlError> {
        std::mem::take(&mut self.notices.lock().unwrap())
    }
}
impl Drop for Transaction {
    fn drop(&mut self) {
        self.complete(false)
    }
}

struct Snapshot {
    xmin: i64,
    xmax: i64,
    xip: Vec<i64>,
}
impl Snapshot {
    fn parse(input: &str) -> Result<Self> {
        let invalid = || {
            SqlError::new(
                "22P02",
                format!("invalid input syntax for type pg_snapshot: \"{input}\""),
            )
        };
        if input.len() > 256 * 1024 {
            return Err(SqlError::new(
                "54000",
                "transaction snapshot input limit exceeded",
            ));
        }
        let number = |s: &str| s.parse::<i64>().ok().filter(|n| *n > 0).ok_or_else(invalid);
        let (xmin, rest) = input.split_once(':').ok_or_else(invalid)?;
        let (xmax, tail) = rest.split_once(':').ok_or_else(invalid)?;
        let (xmin, xmax) = (number(xmin)?, number(xmax)?);
        if xmax < xmin {
            return Err(invalid());
        }
        let mut xip = Vec::new();
        for part in tail.split_terminator(',') {
            let v = number(part)?;
            if v < xmin || v >= xmax || xip.last().is_some_and(|&last| v < last) {
                return Err(invalid());
            }
            if xip.last() != Some(&v) {
                xip.push(v)
            }
            if xip.len() > MAX_XIP {
                return Err(SqlError::new(
                    "54000",
                    "transaction snapshot entry limit exceeded",
                ));
            }
        }
        Ok(Self { xmin, xmax, xip })
    }
    fn render(&self) -> String {
        format!(
            "{}:{}:{}",
            self.xmin,
            self.xmax,
            self.xip
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}
pub fn input(s: &str) -> Result<String> {
    Snapshot::parse(s).map(|v| v.render())
}
pub fn expand(v: &Value) -> Result<Vec<i64>> {
    match v {
        Value::Null => Ok(vec![]),
        Value::Text(s) | Value::Scalar(Scalar::PgSnapshot, s) => Ok(Snapshot::parse(s)?.xip),
        _ => Err(SqlError::new("XX000", "invalid transaction snapshot")),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Function {
    Compare,
    Current,
    Assigned,
    Snapshot,
    Status,
    Min,
    Max,
    Xip,
    Visible,
}
impl Function {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "xid8cmp" => Self::Compare,
            "txid_current" | "pg_current_xact_id" => Self::Current,
            "txid_current_if_assigned" | "pg_current_xact_id_if_assigned" => Self::Assigned,
            "txid_current_snapshot" | "pg_current_snapshot" => Self::Snapshot,
            "txid_status" | "pg_xact_status" => Self::Status,
            "txid_snapshot_xmin" | "pg_snapshot_xmin" => Self::Min,
            "txid_snapshot_xmax" | "pg_snapshot_xmax" => Self::Max,
            "txid_snapshot_xip" | "pg_snapshot_xip" => Self::Xip,
            "txid_visible_in_snapshot" | "pg_visible_in_snapshot" => Self::Visible,
            _ => return None,
        })
    }
    pub fn bind(self, name: &str, args: Vec<Bound>, context: BindingContext) -> Result<Bound> {
        let (id, snapshot) = if name.starts_with("txid_") {
            (Type::Int8, Type::TxidSnapshot)
        } else {
            (XID8, PG_SNAPSHOT)
        };
        let (params, ty): (&[Type], Type) = match self {
            Self::Compare => (&[id, id], Type::Int4),
            Self::Current | Self::Assigned => (&[], id),
            Self::Snapshot => (&[], snapshot),
            Self::Status => (&[id], Type::Text),
            Self::Min | Self::Max | Self::Xip => (&[snapshot], id),
            Self::Visible => (&[id, snapshot], Type::Bool),
        };
        let invalid = || {
            SqlError::new(
                "42883",
                format!("function {name} does not exist for these arguments"),
            )
        };
        if args.len() != params.len() {
            return Err(invalid());
        }
        let args = args
            .into_iter()
            .zip(params)
            .map(|(arg, &target)| {
                if arg.ty != target
                    && arg.ty != Type::Unknown
                    && !(target == Type::Int8 && matches!(arg.ty, Type::Int2 | Type::Int4))
                {
                    return Err(invalid());
                }
                bind::coerce_with_context(arg, target, context)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Bound {
            kind: Kind::Txid(self, args),
            ty,
            label: name.into(),
        })
    }
    pub fn evaluate(self, ty: Type, args: &[Value], context: EvaluationContext) -> Result<Value> {
        if args.contains(&Value::Null) {
            return Ok(Value::Null);
        }
        if let (Self::Compare, [a, b]) = (self, args) {
            return Ok(Value::Integer(super::order::compare(a, b) as i64));
        }
        if let [Value::Scalar(Scalar::Xid8, id), ..] = args {
            let n = number(id)?;
            if n > i64::MAX as u64 {
                if self == Self::Visible {
                    return Ok(Value::Bool(false));
                }
                return Err(SqlError::new(
                    "22023",
                    format!("transaction ID {id} is in the future"),
                ));
            }
        }
        let args = args
            .iter()
            .map(|v| {
                Ok(match v {
                    Value::Scalar(Scalar::Xid8, n) => Value::Integer(number(n)? as i64),
                    Value::Scalar(Scalar::PgSnapshot, s) => Value::Text(s.clone()),
                    v => v.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(match (ty, self.execute(&args, context)?) {
            (XID8, Value::Integer(id)) => xid8(id),
            (PG_SNAPSHOT, Value::Text(s)) => Value::Scalar(Scalar::PgSnapshot, s),
            (_, value) => value,
        })
    }
    fn execute(self, args: &[Value], context: EvaluationContext) -> Result<Value> {
        if args.contains(&Value::Null) {
            return Ok(Value::Null);
        }
        let transaction = || {
            context
                .txid
                .ok_or_else(|| SqlError::new("0A000", "transaction identity requires a session"))
        };
        match (self, args) {
            (Self::Current, []) => Ok(Value::Integer(transaction()?.assign())),
            (Self::Assigned, []) => Ok(transaction()?
                .id
                .get()
                .copied()
                .map_or(Value::Null, Value::Integer)),
            (Self::Snapshot, []) => {
                let h = IDS.lock().unwrap();
                // The upper boundary follows the most recently completed ID.
                let xmax = h.done.last_key_value().map_or(FIRST, |(&id, _)| id + 1);
                let xmin = h.active.first().copied().unwrap_or(xmax).min(xmax);
                let xip = h.active.range(..xmax).copied().collect();
                Ok(Value::Text(Snapshot { xmin, xmax, xip }.render()))
            }
            (Self::Status, [Value::Integer(id)]) => {
                let mut h = IDS.lock().unwrap();
                if *id < 0 || *id >= h.next {
                    return Err(SqlError::new(
                        "22023",
                        format!("transaction ID {id} is in the future"),
                    ));
                }
                let state = if matches!(id, 1 | 2) {
                    "committed"
                } else if h.active.contains(id) {
                    "in progress"
                } else {
                    let History { done, recent, .. } = &mut *h;
                    match recent.lookup(done, *id) {
                        Some(true) => "committed",
                        Some(false) => "aborted",
                        None => return Ok(Value::Null),
                    }
                };
                Ok(Value::Text(state.into()))
            }
            (Self::Min, [Value::Text(s)]) => Ok(Value::Integer(Snapshot::parse(s)?.xmin)),
            (Self::Max, [Value::Text(s)]) => Ok(Value::Integer(Snapshot::parse(s)?.xmax)),
            (Self::Visible, [Value::Integer(id), Value::Text(s)]) => {
                let snap = Snapshot::parse(s)?;
                Ok(Value::Bool(
                    *id < snap.xmin || (*id < snap.xmax && snap.xip.binary_search(id).is_err()),
                ))
            }
            (Self::Xip, _) => Err(SqlError::new(
                "0A000",
                "snapshot expansion requires a standalone projection",
            )),
            _ => Err(SqlError::new(
                "XX000",
                "invalid transaction function operands",
            )),
        }
    }
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Value> {
    let invalid = || SqlError::new("22P03", "invalid external pg_snapshot data");
    if bytes.len() < 20 {
        return Err(invalid());
    }
    let count = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
    if count > MAX_XIP || bytes.len() != 20 + count * 8 {
        return Err(invalid());
    }
    let mut values = bytes[4..]
        .chunks_exact(8)
        .map(|v| i64::from_be_bytes(v.try_into().unwrap()));
    let snapshot = Snapshot {
        xmin: values.next().unwrap(),
        xmax: values.next().unwrap(),
        xip: values.collect(),
    };
    input(&snapshot.render())
        .map(Value::Text)
        .map_err(|_| invalid())
}
pub(crate) fn encode(text: &str) -> Result<Vec<u8>> {
    let snapshot = Snapshot::parse(text)?;
    let mut bytes = (snapshot.xip.len() as u32).to_be_bytes().to_vec();
    for n in [snapshot.xmin, snapshot.xmax]
        .into_iter()
        .chain(snapshot.xip)
    {
        bytes.extend_from_slice(&n.to_be_bytes());
    }
    Ok(bytes)
}

#[test]
fn recent_status_cache_refreshes_and_evicts() {
    let mut done = BTreeMap::from([(1, true), (2, false)]);
    let mut cache = Recent::new();
    assert_eq!(cache.lookup(&done, 1), Some(true));
    assert_eq!(cache.lookup(&done, 2), Some(false));
    assert_eq!((cache.reads, cache.hits), (1, 1));
    done.remove(&1);
    cache.update(1, None);
    assert_eq!(cache.lookup(&done, 1), None);
    for id in 1..=8 {
        assert_eq!(cache.lookup(&done, id * PAGE), None);
    }
    assert_eq!(cache.pages.len(), 8);
    assert_eq!(cache.lookup(&done, 2), Some(false));
    assert_eq!(cache.reads, 10);
}
