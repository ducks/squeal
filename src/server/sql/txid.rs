use super::{
    bind::{self, Bound, Kind},
    types::*,
};
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
};

const MAX_XIP: usize = 8192;
const HISTORY: usize = 65536;
const FIRST: i64 = 16384;

struct History {
    next: i64,
    active: std::collections::BTreeSet<i64>,
    done: BTreeMap<i64, bool>,
}
static IDS: Mutex<History> = Mutex::new(History {
    next: FIRST,
    active: std::collections::BTreeSet::new(),
    done: BTreeMap::new(),
});

#[derive(Default, Debug)]
pub struct Transaction {
    id: OnceLock<i64>,
    notices: Mutex<Vec<SqlError>>,
    copy_boundaries: Mutex<Option<Vec<usize>>>,
}
impl Transaction {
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
        if let Some(id) = self.id.take() {
            let mut h = IDS.lock().unwrap();
            h.active.remove(&id);
            h.done.insert(id, committed);
            if h.done.len() > HISTORY {
                h.done.pop_first();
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
        let mut notices = self.notices.lock().unwrap();
        if notices.len() >= 128 {
            return Err(SqlError::new("54000", "too many routine notices"));
        }
        notices.push(SqlError::new("00000", message));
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
        Value::Text(s) => Ok(Snapshot::parse(s)?.xip),
        _ => Err(SqlError::new("XX000", "invalid transaction snapshot")),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Function {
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
            "txid_current" => Self::Current,
            "txid_current_if_assigned" => Self::Assigned,
            "txid_current_snapshot" => Self::Snapshot,
            "txid_status" => Self::Status,
            "txid_snapshot_xmin" => Self::Min,
            "txid_snapshot_xmax" => Self::Max,
            "txid_snapshot_xip" => Self::Xip,
            "txid_visible_in_snapshot" => Self::Visible,
            _ => return None,
        })
    }
    pub fn bind(self, name: &str, args: Vec<Bound>, context: BindingContext) -> Result<Bound> {
        use Type::{Int8 as I, TxidSnapshot as S};
        let (params, ty): (&[Type], Type) = match self {
            Self::Current | Self::Assigned => (&[], I),
            Self::Snapshot => (&[], S),
            Self::Status => (&[I], Type::Text),
            Self::Min | Self::Max | Self::Xip => (&[S], I),
            Self::Visible => (&[I, S], Type::Bool),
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
                    && !(target == I && matches!(arg.ty, Type::Int2 | Type::Int4))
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
    pub fn evaluate(self, args: &[Value], context: EvaluationContext) -> Result<Value> {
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
                let h = IDS.lock().unwrap();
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
                    match h.done.get(id) {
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
