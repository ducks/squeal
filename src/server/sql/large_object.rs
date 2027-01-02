//! Transactional large objects. Sparse gaps cost no data pages.
use super::{
    bind::{self, Bound, Kind},
    types::*,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

const PAGE: usize = 2048;
const MAX_SIZE: u64 = (i32::MAX as u64 + 1) * PAGE as u64;
const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registry {
    next: u32,
    objects: Arc<BTreeMap<u32, Object>>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    owner: u32,
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    public_read: Option<bool>,
    len: u64,
    pages: BTreeMap<u32, Arc<Vec<u8>>>,
}
impl Object {
    fn write(&mut self, mut offset: u64, mut bytes: &[u8]) -> Result<()> {
        if offset.saturating_add(bytes.len() as u64) > MAX_SIZE || bytes.len() > MAX_BYTES {
            return Err(limit());
        }
        while !bytes.is_empty() {
            let index = (offset / PAGE as u64) as u32;
            let start = (offset % PAGE as u64) as usize;
            let n = (PAGE - start).min(bytes.len());
            let page = Arc::make_mut(self.pages.entry(index).or_default());
            if page.len() < start + n {
                page.resize(start + n, 0);
            }
            page[start..start + n].copy_from_slice(&bytes[..n]);
            offset += n as u64;
            self.len = self.len.max(offset);
            bytes = &bytes[n..];
        }
        Ok(())
    }
    fn read(&self, offset: u64, requested: u64) -> Result<Vec<u8>> {
        let n = self.len.saturating_sub(offset).min(requested);
        if n > MAX_BYTES as u64 {
            return Err(SqlError::new(
                "54000",
                "large object read request is too large",
            ));
        }
        let mut bytes = vec![0; n as usize];
        for (&index, data) in self.pages.range((offset / PAGE as u64) as u32..) {
            let base = u64::from(index) * PAGE as u64;
            if base >= offset + n {
                break;
            }
            let start = offset.max(base);
            let end = (offset + n).min(base + data.len() as u64);
            if start < end {
                bytes[(start - offset) as usize..(end - offset) as usize]
                    .copy_from_slice(&data[(start - base) as usize..(end - base) as usize]);
            }
        }
        Ok(bytes)
    }
}

fn limit() -> SqlError {
    SqlError::new("54000", "large object storage limit exceeded")
}
impl Registry {
    pub(super) fn empty(&self) -> bool {
        self.next == 0 && self.objects.is_empty()
    }
    pub(super) fn size(&self) -> usize {
        self.objects
            .values()
            .map(|o| 128 + o.comment.as_ref().map_or(0, String::len) + o.pages.len() * (PAGE + 64))
            .sum()
    }
    pub(super) fn validate(&self) -> Result<()> {
        if self.objects.len() > 4096
            || self.size() > MAX_BYTES
            || self.objects.iter().any(|(&id, o)| {
                id == 0
                    || o.owner == 0
                    || o.comment
                        .as_deref()
                        .is_some_and(|s| s.is_empty() || s.contains('\0'))
                    || o.len > MAX_SIZE
                    || o.pages.iter().any(|(&n, data)| {
                        data.len() > PAGE || u64::from(n) * PAGE as u64 + data.len() as u64 > o.len
                    })
            })
        {
            return Err(SqlError::new("XX001", "invalid large object storage"));
        }
        Ok(())
    }
    fn create(&mut self, mut id: u32, owner: u32, data: &[u8]) -> Result<Value> {
        if id == 0 {
            loop {
                id = self.next.max(16384);
                self.next = id.checked_add(1).ok_or_else(limit)?;
                if !self.objects.contains_key(&id) {
                    break;
                }
            }
        }
        if self.objects.contains_key(&id) {
            return Err(SqlError::new(
                "23505",
                "duplicate key value violates unique constraint \"pg_largeobject_metadata_oid_index\"",
            ));
        }
        if self.objects.len() >= 4096 {
            return Err(limit());
        }
        let mut object = Object {
            owner,
            comment: None,
            public_read: None,
            len: 0,
            pages: BTreeMap::new(),
        };
        object.write(0, data)?;
        Arc::make_mut(&mut self.objects).insert(id, object);
        if self.size() > MAX_BYTES {
            return Err(limit());
        }
        Ok(Value::Integer(id.into()))
    }
    fn get(&self, id: u32, actor: u32, read: bool) -> Result<&Object> {
        let object = self
            .objects
            .get(&id)
            .ok_or_else(|| SqlError::new("42704", format!("large object {id} does not exist")))?;
        if actor != 10 && actor != object.owner && !(read && object.public_read == Some(true)) {
            return Err(SqlError::new(
                "42501",
                format!("permission denied for large object {id}"),
            ));
        }
        Ok(object)
    }
}

#[derive(Debug)]
pub(crate) struct Frame(Mutex<(Registry, bool)>, bool);
impl Frame {
    pub(super) fn new(store: &Registry) -> Self {
        Self(Mutex::new((store.clone(), false)), false)
    }
    pub(super) fn read_only(store: &Registry) -> Self {
        Self(Mutex::new((store.clone(), false)), true)
    }
    pub(super) fn changes(self) -> Option<Registry> {
        let (data, dirty) = self.0.into_inner().unwrap();
        dirty.then_some(data)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Operation {
    Create,
    Creat,
    FromBytes,
    Import,
    Export,
    Get,
    Put,
    Unlink,
    Open,
    Close,
    Read,
    Write,
    Seek(bool),
    Tell(bool),
    Truncate(bool),
}
impl Operation {
    pub(super) fn named(name: &str) -> Option<Self> {
        Some(match name.strip_prefix("pg_catalog.").unwrap_or(name) {
            "lo_create" => Self::Create,
            "lo_creat" => Self::Creat,
            "lo_from_bytea" => Self::FromBytes,
            "lo_import" => Self::Import,
            "lo_export" => Self::Export,
            "lo_get" => Self::Get,
            "lo_put" => Self::Put,
            "lo_unlink" => Self::Unlink,
            "lo_open" => Self::Open,
            "lo_close" => Self::Close,
            "loread" => Self::Read,
            "lowrite" => Self::Write,
            "lo_lseek" => Self::Seek(false),
            "lo_lseek64" => Self::Seek(true),
            "lo_tell" => Self::Tell(false),
            "lo_tell64" => Self::Tell(true),
            "lo_truncate" => Self::Truncate(false),
            "lo_truncate64" => Self::Truncate(true),
            _ => return None,
        })
    }
    pub(super) fn bind(
        self,
        name: &str,
        args: Vec<Bound>,
        context: BindingContext,
    ) -> Result<Bound> {
        use Type::{Bytea, Int4, Oid};
        let (params, ty): (&[Type], Type) = match self {
            Self::Create => (&[Oid], Oid),
            Self::Creat => (&[Int4], Oid),
            Self::FromBytes => (&[Oid, Bytea], Oid),
            Self::Import if args.len() == 2 => (&[Type::Text, Oid], Oid),
            Self::Import => (&[Type::Text], Oid),
            Self::Export => (&[Oid, Type::Text], Int4),
            Self::Get if args.len() == 3 => (&[Oid, Type::Int8, Int4], Bytea),
            Self::Get => (&[Oid], Bytea),
            Self::Put => (&[Oid, Type::Int8, Bytea], Type::Void),
            Self::Unlink => (&[Oid], Int4),
            Self::Open => (&[Oid, Int4], Int4),
            Self::Close | Self::Tell(false) => (&[Int4], Int4),
            Self::Read => (&[Int4, Int4], Bytea),
            Self::Write => (&[Int4, Bytea], Int4),
            Self::Seek(false) => (&[Int4, Int4, Int4], Int4),
            Self::Seek(true) => (&[Int4, Type::Int8, Int4], Type::Int8),
            Self::Tell(true) => (&[Int4], Type::Int8),
            Self::Truncate(false) => (&[Int4, Int4], Int4),
            Self::Truncate(true) => (&[Int4, Type::Int8], Int4),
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
            .map(|(arg, &ty)| {
                if arg.ty != ty
                    && arg.ty != Type::Unknown
                    && !matches!(
                        (arg.ty, ty),
                        (Type::Int2 | Int4 | Type::Int8, Oid)
                            | (Type::Int2, Int4)
                            | (Type::Int2 | Int4, Type::Int8)
                    )
                {
                    return Err(invalid());
                }
                bind::coerce_with_context(arg, ty, context)
            })
            .collect::<Result<_>>()?;
        Ok(Bound {
            kind: Kind::LargeObject(self, args),
            ty,
            label: name.into(),
        })
    }
    pub(super) fn evaluate(self, args: &[Value], context: EvaluationContext) -> Result<Value> {
        if args.contains(&Value::Null) {
            return Ok(Value::Null);
        }
        if context.objects.is_some_and(|frame| frame.1) && !matches!(self, Self::Export | Self::Get)
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported large object operation in a restricted context",
            ));
        }
        if context.txid.is_some_and(|tx| tx.read_only) {
            let operation = match self {
                Self::Create => "lo_create()",
                Self::Import => "lo_import()",
                Self::Creat => "lo_creat()",
                Self::Unlink => "lo_unlink()",
                Self::FromBytes => "lo_from_bytea()",
                Self::Put => "lo_put()",
                Self::Truncate(true) => "lo_truncate64()",
                Self::Truncate(false) => "lo_truncate()",
                Self::Write => "lowrite()",
                Self::Open if matches!(args.get(1),Some(Value::Integer(mode)) if mode&0x20000!=0) => {
                    "lo_open(INV_WRITE)"
                }
                _ => "",
            };
            if !operation.is_empty() {
                return Err(super::transaction::read_only_error(operation));
            }
        }
        let frame = context.objects.ok_or_else(|| {
            SqlError::new(
                "0A000",
                "large object operations require an executing statement",
            )
        })?;
        let actor = context.role_oid.unwrap_or(10);
        let mut state = frame.0.lock().unwrap();
        let (objects, dirty) = &mut *state;
        if matches!(self, Self::Import | Self::Export) {
            if actor != 10 {
                return Err(SqlError::new(
                    "42501",
                    "permission denied for large object file operation",
                ));
            }
            let tx = context.txid.ok_or_else(|| {
                SqlError::new("0A000", "large object files require a transaction")
            })?;
            match args {
                [Value::Text(path), ..] if self == Self::Import => {
                    let id = match args.get(1) {
                        Some(Value::Integer(v)) => *v as u32,
                        _ => 0,
                    };
                    let data = tx.file_roots.import_object(path)?;
                    let result = objects.create(id, actor, &data)?;
                    *dirty = true;
                    tx.assign();
                    return Ok(result);
                }
                [Value::Integer(id), Value::Text(path)] if self == Self::Export => {
                    let data = objects.get(*id as u32, actor, true)?.read(0, u64::MAX)?;
                    tx.file_roots.export_object(path, &data)?;
                    return Ok(Value::Integer(1));
                }
                _ => return Err(SqlError::new("XX000", "invalid file operation arguments")),
            }
        }
        let Value::Integer(arg) = args[0] else {
            return Err(SqlError::new("XX000", "invalid large object arguments"));
        };
        let id = arg as u32;
        let result = match self {
            Self::Create => objects.create(id, actor, &[])?,
            Self::Creat => objects.create(0, actor, &[])?,
            Self::FromBytes => {
                let Value::Bytes(bytes) = &args[1] else {
                    return Err(SqlError::new("XX000", "invalid large object payload"));
                };
                objects.create(id, actor, bytes)?
            }
            Self::Get => {
                let (start, n) = match args {
                    [_, Value::Integer(start), Value::Integer(n)] => (
                        *start,
                        u64::try_from(*n).map_err(|_| {
                            SqlError::new("22023", "requested length cannot be negative")
                        })?,
                    ),
                    _ => (0, u64::MAX),
                };
                return Ok(Value::Bytes(
                    objects.get(id, actor, true)?.read(seek(start)?, n)?,
                ));
            }
            Self::Put => {
                let [_, Value::Integer(start), Value::Bytes(data)] = args else {
                    return Err(SqlError::new("XX000", "invalid large object write"));
                };
                objects.get(id, actor, false)?;
                Arc::make_mut(&mut objects.objects)
                    .get_mut(&id)
                    .unwrap()
                    .write(seek(*start)?, data)?;
                if objects.size() > MAX_BYTES {
                    return Err(limit());
                }
                Value::Text(String::new())
            }
            Self::Unlink => {
                objects.get(id, actor, false)?;
                Arc::make_mut(&mut objects.objects).remove(&id);
                if let Some(tx) = context.txid {
                    tx.large
                        .lock()
                        .unwrap()
                        .open
                        .retain(|_, handle| handle.id != id);
                }
                Value::Integer(1)
            }
            op => {
                let tx = context.txid.ok_or_else(|| {
                    SqlError::new(
                        "0A000",
                        "large object descriptors require transaction context",
                    )
                })?;
                let value = tx.large.lock().unwrap().call(op, args, objects, actor)?;
                if !matches!(op, Self::Write | Self::Truncate(_)) {
                    return Ok(value);
                }
                if objects.size() > MAX_BYTES {
                    return Err(limit());
                }
                value
            }
        };
        *dirty = true;
        if let Some(tx) = context.txid {
            tx.assign();
        }
        Ok(result)
    }
}

fn seek(offset: i64) -> Result<u64> {
    if offset < 0 || offset as u64 > MAX_SIZE {
        return Err(SqlError::new(
            "22023",
            format!("invalid large object seek target: {offset}"),
        ));
    }
    Ok(offset as u64)
}

#[derive(Default, Debug)]
pub(super) struct Handles {
    counter: u64,
    open: BTreeMap<i64, Handle>,
}
#[derive(Debug)]
struct Handle {
    mark: u64,
    id: u32,
    offset: u64,
    snapshot: Option<Object>,
}
impl Handles {
    pub(super) fn mark(&self) -> u64 {
        self.counter
    }
    pub(super) fn rollback(&mut self, mark: u64) {
        self.open.retain(|_, h| h.mark <= mark);
    }
    fn call(
        &mut self,
        op: Operation,
        args: &[Value],
        registry: &mut Registry,
        actor: u32,
    ) -> Result<Value> {
        use Operation::*;
        let int = |i: usize| match args.get(i) {
            Some(Value::Integer(v)) => Ok(*v),
            _ => Err(SqlError::new("XX000", "invalid descriptor arguments")),
        };
        let fd = int(0)?;
        if op == Open {
            let id = fd as u32;
            let mode = int(1)?;
            if mode & 0x60000 == 0 {
                return Err(SqlError::new(
                    "22023",
                    format!("invalid flags for opening a large object: {mode}"),
                ));
            }
            let object = registry.get(id, actor, mode & 0x20000 == 0)?;
            let fd = (0..256)
                .find(|i| !self.open.contains_key(i))
                .ok_or_else(limit)?;
            self.counter += 1;
            let snapshot = (mode & 0x20000 == 0).then(|| object.clone());
            if let Some(obj) = snapshot.as_ref() {
                let pages = self
                    .open
                    .values()
                    .filter_map(|h| h.snapshot.as_ref())
                    .map(|s| s.pages.len())
                    .sum::<usize>();
                if (pages + obj.pages.len()) * PAGE > MAX_BYTES * 2 {
                    return Err(limit());
                }
            }
            self.open.insert(
                fd,
                Handle {
                    mark: self.counter,
                    id,
                    offset: 0,
                    snapshot,
                },
            );
            return Ok(Value::Integer(fd));
        }
        let handle = self.open.get_mut(&fd).ok_or_else(|| {
            SqlError::new("42704", format!("invalid large-object descriptor: {fd}"))
        })?;
        if op == Close {
            self.open.remove(&fd);
            return Ok(Value::Integer(0));
        }
        let object = match &handle.snapshot {
            Some(s) => s,
            None => registry.get(handle.id, actor, false)?,
        };
        match op {
            Read => {
                let n = int(1)?.max(0) as u64;
                let data = object.read(handle.offset, n)?;
                handle.offset += data.len() as u64;
                Ok(Value::Bytes(data))
            }
            Seek(wide) | Tell(wide) => {
                if matches!(op, Seek(_)) {
                    let base = match int(2)? {
                        0 => 0,
                        1 => handle.offset,
                        2 => object.len,
                        _ => return Err(SqlError::new("22023", "invalid whence setting")),
                    };
                    handle.offset = seek((base as i64).saturating_add(int(1)?))?;
                }
                if !wide && handle.offset > i32::MAX as u64 {
                    let name = if matches!(op, Seek(_)) {
                        "lo_lseek"
                    } else {
                        "lo_tell"
                    };
                    return Err(SqlError::new(
                        "22003",
                        format!("{name} result out of range for large-object descriptor {fd}"),
                    ));
                }
                Ok(Value::Integer(handle.offset as i64))
            }
            Write | Truncate(_) => {
                if handle.snapshot.is_some() {
                    return Err(SqlError::new(
                        "55000",
                        format!("large object descriptor {fd} was not opened for writing"),
                    ));
                }
                let obj = Arc::make_mut(&mut registry.objects)
                    .get_mut(&handle.id)
                    .unwrap();
                if op == Write {
                    let Value::Bytes(data) = &args[1] else {
                        return Err(SqlError::new("XX000", "invalid descriptor write"));
                    };
                    obj.write(handle.offset, data)?;
                    handle.offset += data.len() as u64;
                    Ok(Value::Integer(data.len() as i64))
                } else {
                    let size = seek(int(1)?)?;
                    let last = (size / PAGE as u64) as u32;
                    let rem = (size % PAGE as u64) as usize;
                    obj.pages.retain(|&n, _| n <= last);
                    Arc::make_mut(obj.pages.entry(last).or_default()).resize(rem, 0);
                    obj.len = size;
                    Ok(Value::Integer(0))
                }
            }
            _ => Err(SqlError::new("XX000", "invalid descriptor operation")),
        }
    }
}

impl Registry {
    pub(super) fn owners(&self) -> impl Iterator<Item = u32> + '_ {
        self.objects.values().map(|o| o.owner)
    }
    pub(super) fn owned(&self, owner: u32) -> impl Iterator<Item = String> + '_ {
        self.objects
            .iter()
            .filter(move |(_, o)| o.owner == owner)
            .map(|(oid, _)| format!("owner of large object {oid}"))
    }
    pub(super) fn description(&self, id: u32) -> Option<String> {
        self.objects.get(&id)?.comment.clone()
    }
    pub(super) fn metadata(
        &self,
        acl: impl Fn(u32, Option<bool>) -> Result<Value>,
    ) -> Vec<Vec<Value>> {
        self.objects
            .iter()
            .map(|(&oid, o)| {
                vec![
                    Value::Integer(oid.into()),
                    Value::Integer(o.owner.into()),
                    acl(o.owner, o.public_read).expect("validated owner"),
                ]
            })
            .collect()
    }
    pub(super) fn alter(
        &mut self,
        id: u32,
        actor: u32,
        change: super::parser::administration::LargeChange,
        roles: &BTreeMap<String, u32>,
    ) -> Result<&'static str> {
        use super::parser::administration::LargeChange::*;
        let object = Arc::make_mut(&mut self.objects)
            .get_mut(&id)
            .ok_or_else(|| SqlError::new("42704", format!("large object {id} does not exist")))?;
        if actor != 10 && actor != object.owner {
            return Err(SqlError::new(
                "42501",
                format!("must be owner of large object {id}"),
            ));
        }
        match change {
            Owner(name) => {
                let oid = *roles.get(&name).ok_or_else(|| {
                    SqlError::new("42704", format!("role \"{name}\" does not exist"))
                })?;
                if actor != 10 && actor != oid {
                    return Err(SqlError::new(
                        "42501",
                        format!("must be able to SET ROLE \"{name}\""),
                    ));
                }
                object.owner = oid;
                Ok("ALTER LARGE OBJECT")
            }
            Comment(text) => {
                object.comment = text;
                Ok("COMMENT")
            }
            PublicRead(grant) => {
                object.public_read = Some(grant);
                Ok(if grant { "GRANT" } else { "REVOKE" })
            }
        }
    }
}

impl Registry {
    pub(super) fn pages(&self) -> Vec<Vec<Value>> {
        self.objects
            .iter()
            .flat_map(|(&oid, o)| {
                o.pages.iter().map(move |(&index, data)| {
                    vec![
                        Value::Integer(oid.into()),
                        Value::Integer(index.into()),
                        Value::Bytes((**data).clone()),
                    ]
                })
            })
            .collect()
    }
}
