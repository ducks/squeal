use super::*;
use std::sync::{Arc, OnceLock, Weak};
mod hash;
mod pending;
mod scan;
use crate::sql::array::Element;
pub(super) use hash::{maintain, resolve};

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
struct Word(String);

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
enum Key {
    Scalar(Box<Value>),
    Integer(i64),
    Hash(u32),
    // A thin pointer keeps existing array postings at their original size.
    Lexeme(Box<Word>),
    Additional(u8, Box<Key>),
    NullElement,
    // Preserve the original array-only encoding for existing stores.
    #[serde(rename = "EmptyArray")]
    EmptyItem,
    #[serde(rename = "NullArray")]
    NullItem,
}

impl Key {
    fn lexeme(word: &str) -> Self {
        Self::Lexeme(Box::new(Word(word.into())))
    }

    fn bytes(&self) -> usize {
        std::mem::size_of::<Posting>()
            + match self {
                Self::Additional(_, inner) => inner.bytes(),
                Self::Scalar(v) => std::mem::size_of::<Value>() + v.bytes(),
                Self::Lexeme(word) => std::mem::size_of::<Word>() + word.0.len(),
                _ => 0,
            }
    }
}

type Posting = (Key, usize);

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub(super) name: String,
    pub(super) column: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fastupdate: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    additional: Vec<usize>,
    // Keep legacy GIN postings byte compatible when the method is absent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) hash: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) class: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fillfactor: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    equality: Option<i64>,
    #[serde(skip)]
    buckets: std::sync::OnceLock<std::sync::Arc<[usize]>>,
    postings: Arc<Vec<Posting>>,
    #[serde(skip)]
    validated: OnceLock<Arc<Proof>>,
}

// Only extract's inputs affect posting contents. Column compatibility and
// index options are checked separately on every validation.
struct Proof {
    scalar: bool,
    rows: Arc<()>,
    postings: Weak<Vec<Posting>>,
    column: usize,
    additional: Vec<usize>,
    equality: Option<i64>,
}

impl Definition {
    pub(super) fn build(
        name: String,
        columns: &[usize],
        table: &Table,
        gin: Option<&crate::sql::scalar_gin::Installation>,
        sort_kb: u32,
    ) -> Result<Self> {
        let Some((&column, others)) = columns.split_first() else {
            return Err(SqlError::new(
                "0A000",
                "posting index requires a supported column",
            ));
        };
        Self {
            name,
            hash: false,
            fastupdate: None,
            pending_limit: None,
            pending: Vec::new(),
            class: gin.and_then(|g| g.class(table.columns[column].ty)),
            column,
            additional: others.to_vec(),
            fillfactor: None,
            equality: None,
            buckets: Default::default(),
            postings: Arc::default(),
            validated: OnceLock::new(),
        }
        .build_postings(table, sort_kb)
    }

    // Evaluate a single-column search once per distinct key, then expand
    // matching posting lists into the heap bitmap. No heap reads here.
    pub(super) fn scalar_positions(
        &self,
        condition: &Bound,
        context: EvaluationContext,
        mut visit: impl FnMut(usize) -> Result<()>,
    ) -> Result<()> {
        let mut key_row = vec![Value::Null; self.column + 1];
        let mut tail = self.postings.as_slice();
        while let Some((key, _)) = tail.first() {
            context.check_timeout()?;
            let Key::Scalar(value) = key else { break };
            let end = tail.partition_point(|(k, _)| k == key);
            key_row[self.column] = (**value).clone();
            if bind::evaluate(condition, &key_row, &[], context)? == Value::Bool(true) {
                for (_, pos) in &tail[..end] {
                    visit(*pos)?;
                }
            }
            tail = &tail[end..];
        }
        Ok(())
    }
    pub(super) fn columns(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.column).chain(self.additional.iter().copied())
    }
    fn check_column(&self, table: &Table) -> Result<()> {
        if self.name.is_empty() || self.name.len() > 63 || self.name.contains('\0') {
            return Err(limit("invalid stored posting index name"));
        }
        if !self.additional.is_empty()
            && (self.hash
                || self.class.is_some()
                || self.additional.len() >= 32
                || !self.columns().all(|i| {
                    matches!(
                        table.columns.get(i).map(|c| c.ty),
                        Some(Type::Array(Element::Int4 | Element::Int8 | Element::Text))
                    )
                }))
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported multi-column posting index",
            ));
        }
        let ty = table.columns.get(self.column).map(|c| c.ty);
        if self
            .pending_limit
            .is_some_and(|n| !(64..=2_147_483_647).contains(&n))
            || (!self.pending.is_empty()
                || self.fastupdate.is_some()
                || self.pending_limit.is_some())
                && (!matches!(ty, Some(Type::Array(_))) || self.hash || self.class.is_some())
            || self.pending.windows(2).any(|pair| pair[1] <= pair[0])
            || self
                .pending
                .last()
                .is_some_and(|n| *n as usize >= table.rows.len())
        {
            return Err(limit("invalid GIN pending list"));
        }
        if self.class.is_some() {
            if self.hash
                || self.fillfactor.is_some()
                || self.equality.is_some()
                || !ty.is_some_and(|ty| {
                    crate::sql::scalar_gin::CLASSES
                        .iter()
                        .any(|c| c.1 == ty.oid())
                })
            {
                return Err(limit("invalid scalar GIN definition"));
            }
            return Ok(());
        }
        if self.hash {
            if self.fillfactor.is_some_and(|f| !(10..=100).contains(&f))
                || (self.equality.is_some()
                    && !matches!(ty, Some(Type::Int2 | Type::Int4 | Type::Int8)))
            {
                return Err(limit("invalid hash options"));
            }
            if ty.is_some_and(Type::is_mac)
                || matches!(
                    ty,
                    Some(
                        Type::Enum(_)
                            | crate::sql::txid::XID8
                            | Type::Range(crate::sql::ranges::Kind::Numeric)
                            | crate::sql::ranges::multirange::NUMERIC
                            | Type::Uuid
                            | Type::Int2
                            | Type::Int4
                            | Type::Int8
                            | Type::Float4
                            | Type::Float8
                            | Type::Text
                            | Type::Name
                            | Type::Varchar(_)
                    )
                )
            {
                return Ok(());
            }
            return Err(SqlError::new("0A000", "unsupported hash index key type"));
        }
        if self.equality.is_some() || self.fillfactor.is_some() {
            return Err(limit("hash options on a GIN index"));
        }
        match ty {
            Some(Type::TsVector | Type::Array(Element::Int4 | Element::Int8 | Element::Text)) => {
                Ok(())
            }
            Some(Type::Int2 | Type::Int4 | Type::Int8) => Err(SqlError::new(
                "42704",
                "no default operator class for GIN on an integer",
            )),
            Some(_) => Err(SqlError::new(
                "0A000",
                "only supported array and tsvector GIN keys may be indexed",
            )),
            None => Err(limit("invalid stored GIN column")),
        }
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.pending.len() * std::mem::size_of::<u32>()
            + self.name.len()
            + self.additional.len() * 2 * std::mem::size_of::<usize>()
            + self.directory_bytes(self.postings.len())
            + self
                .postings
                .iter()
                .map(|(key, _)| key.bytes())
                .sum::<usize>()
    }

    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        self.check_column(table)?;
        if self.validated.get().is_some_and(|proof| {
            proof.scalar == self.class.is_some()
                && proof.column == self.column
                && proof.additional == self.additional
                && proof.equality == self.equality
                && Arc::ptr_eq(&proof.rows, table.rows.snapshot())
                && proof.postings.ptr_eq(&Arc::downgrade(&self.postings))
        }) {
            return Ok(());
        }
        let mut budget = MAX_BYTES;
        if *self.postings != extract(self, &table.rows, 0, &mut budget, 0)? {
            return Err(limit("invalid stored GIN or hash postings"));
        }
        // Arc::make_mut detaches even a unique vector from weak references.
        self.validated.get_or_init(|| {
            Arc::new(Proof {
                scalar: self.class.is_some(),
                rows: Arc::clone(table.rows.snapshot()),
                postings: Arc::downgrade(&self.postings),
                column: self.column,
                additional: self.additional.clone(),
                equality: self.equality,
            })
        });
        Ok(())
    }

    pub(super) fn project_delta(&mut self, previous: usize, appended: usize) -> anyhow::Result<()> {
        self.buckets.take();
        self.pending.retain_mut(|pos| {
            if (*pos as usize) < previous {
                return false;
            }
            *pos -= previous as u32;
            true
        });
        // Partial hash indexes omit rows outside their key predicate.
        let mut seen = vec![false; previous + appended];
        anyhow::ensure!(
            self.postings.windows(2).all(|p| p[0] < p[1]),
            "invalid GIN or hash posting order"
        );
        for &(_, row) in self.postings.iter() {
            anyhow::ensure!(row < seen.len(), "invalid GIN or hash row position");
            seen[row] = true;
        }
        anyhow::ensure!(
            self.equality.is_some() || seen.into_iter().all(|v| v),
            "missing GIN or hash row"
        );
        self.validated.take();
        Arc::make_mut(&mut self.postings).retain_mut(|(_, row)| {
            if *row < previous {
                return false;
            }
            *row -= previous;
            true
        });
        Ok(())
    }
}

// Inserted enum labels can share an ordinal. Use a stable bucket across
// label renames and recheck equality against every candidate.
fn enum_hash(value: &crate::sql::enums::EnumValue) -> Key {
    Key::Hash((value.ordinal as u32).wrapping_mul(2654435761) ^ value.oid)
}

fn extract(
    index: &Definition,
    rows: &[Vec<Value>],
    offset: usize,
    available: &mut usize,
    sort_kb: u32,
) -> Result<Vec<Posting>> {
    let mut postings = Vec::new();
    let scalar = index.class.is_some();
    let equality = index.equality;
    for (slot, column) in index.columns().enumerate() {
        for (position, row) in rows.iter().enumerate() {
            if equality.is_some_and(|n| row.get(column) != Some(&Value::Integer(n))) {
                continue;
            }
            let mut push = |key: Key| -> Result<()> {
                // The first attribute retains the on-disk single-column layout.
                let key = if slot == 0 {
                    key
                } else {
                    Key::Additional(slot as u8, Box::new(key))
                };
                *available = available
                    .checked_sub(key.bytes())
                    .ok_or_else(|| limit("index posting memory limit exceeded"))?;
                postings.push((key, position + offset));
                Ok(())
            };
            match row.get(column) {
                Some(Value::Null) => push(Key::NullItem)?,
                Some(v) if scalar => push(Key::Scalar(Box::new(v.clone())))?,
                Some(Value::TsVector(vector)) => {
                    // Canonical vectors already contain one entry per distinct lexeme.
                    let words = vector.lexemes();
                    if words.len() == 0 {
                        push(Key::EmptyItem)?;
                    }
                    for word in words {
                        push(Key::lexeme(word))?;
                    }
                }
                Some(Value::Array(array)) if array.values.is_empty() => push(Key::EmptyItem)?,
                Some(Value::Array(array)) => {
                    let mut keys = BTreeSet::new();
                    for value in &array.values {
                        keys.insert(match value {
                            Value::Integer(n) => Key::Integer(*n),
                            Value::Text(s) => Key::lexeme(s),
                            Value::Null => Key::NullElement,
                            _ => return Err(limit("invalid GIN array element")),
                        });
                    }
                    for key in keys {
                        push(key)?;
                    }
                }
                Some(value) => push(hash::key(value).ok_or_else(|| limit("invalid posting row"))?)?,
                None => return Err(limit("missing posting column")),
            }
        }
    }
    // Reserve room for one posting-sized scratch buffer before choosing
    // the run-adaptive sort. Replay and incremental appends use no scratch.
    let scratch = std::mem::size_of_val(postings.as_slice());
    if scratch <= *available && scratch.div_ceil(1024) <= sort_kb as usize {
        postings.sort();
    } else {
        postings.sort_unstable();
    }
    Ok(postings)
}

// Finish all fallible work before changing any index in the table.
pub(super) fn append(table: &mut Table, rows: &[Vec<Value>], mut available: usize) -> Result<()> {
    let mut additions = Vec::with_capacity(table.gin_indexes.len());
    for index in &table.gin_indexes {
        let entries = extract(index, rows, table.rows.len(), &mut available, 0)?;
        let size = index.postings.len();
        let growth = index.directory_bytes(size + entries.len()) - index.directory_bytes(size);
        available = available
            .checked_sub(growth)
            .ok_or_else(|| limit("index posting memory limit exceeded"))?;
        let pending = index.stage_pending(table, rows.len(), &entries);
        available = available
            .checked_sub(
                pending.len().saturating_sub(index.pending.len()) * std::mem::size_of::<u32>(),
            )
            .ok_or_else(|| limit("GIN pending list memory limit exceeded"))?;
        additions.push((entries, pending));
    }
    for (index, (entries, pending)) in table.gin_indexes.iter_mut().zip(additions) {
        index.pending = pending;
        index.buckets.take();
        index.validated.take();
        let postings = Arc::make_mut(&mut index.postings);
        postings.extend(entries);
        postings.sort_unstable();
    }
    Ok(())
}

#[test]
fn gin_postings_distinguish_placeholders_and_deduplicate_per_row() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE lists (ids bigint[])", &mut catalog).unwrap();
    run(
        "INSERT INTO lists VALUES ('{4,4,NULL,NULL}'),('{}'),(NULL)",
        &mut catalog,
    )
    .unwrap();
    run("CREATE INDEX ON lists USING gin (ids)", &mut catalog).unwrap();
    run("INSERT INTO lists VALUES ('{{4,-1},{4,-1}}')", &mut catalog).unwrap();
    let table = catalog.tables.get_mut("lists").unwrap();
    assert_eq!(
        *table.gin_indexes[0].postings,
        [
            (Key::Integer(-1), 3),
            (Key::Integer(4), 0),
            (Key::Integer(4), 3),
            (Key::NullElement, 0),
            (Key::EmptyItem, 1),
            (Key::NullItem, 2)
        ]
    );
    Arc::make_mut(&mut table.gin_indexes[0].postings)[0].0 = Key::Integer(-2);
    assert!(catalog.validate().is_err());
}

#[test]
fn gin_posting_budget_is_shared_and_atomic() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE lists (ids int[])", &mut catalog).unwrap();
    for _ in 0..2 {
        run("CREATE INDEX ON lists USING gin (ids)", &mut catalog).unwrap();
    }
    let table = catalog.tables.get_mut("lists").unwrap();
    let rows = vec![vec![Value::Null]];
    let bytes = (std::mem::size_of::<Posting>() + std::mem::size_of::<u32>()) * 2;
    assert_eq!(append(table, &rows, bytes - 1).unwrap_err().code, "54000");
    assert!(
        table
            .gin_indexes
            .iter()
            .all(|i| i.postings.is_empty() && i.pending.is_empty())
    );
    append(table, &rows, bytes).unwrap();
    assert!(
        table
            .gin_indexes
            .iter()
            .all(|i| *i.postings == [(Key::NullItem, 0)] && i.pending == [0])
    );
}

#[test]
fn gin_tsvector_extracts_distinct_lexemes_and_charges_utf8_bytes() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE docs (v tsvector)", &mut catalog).unwrap();
    run(
        "INSERT INTO docs VALUES ('été:1A alpha:3B été:2D'),(''),(NULL)",
        &mut catalog,
    )
    .unwrap();
    run("CREATE INDEX ON docs USING gin (v)", &mut catalog).unwrap();
    run("INSERT INTO docs VALUES ('alpha:2A,3B')", &mut catalog).unwrap();
    let table = catalog.tables.get_mut("docs").unwrap();
    let index = &table.gin_indexes[0];
    assert_eq!(
        *index.postings,
        [
            (Key::lexeme("alpha"), 0),
            (Key::lexeme("alpha"), 3),
            (Key::lexeme("été"), 0),
            (Key::EmptyItem, 1),
            (Key::NullItem, 2),
        ]
    );
    let before = index.postings.clone();
    let rows = vec![table.rows[0].clone()];
    let bytes =
        (std::mem::size_of::<Posting>() + std::mem::size_of::<Word>()) * 2 + "alphaété".len();
    assert_eq!(append(table, &rows, bytes - 1).unwrap_err().code, "54000");
    assert_eq!(table.gin_indexes[0].postings, before);
    append(table, &rows, bytes).unwrap();
    assert_eq!(table.gin_indexes[0].postings.len(), before.len() + 2);
}

#[test]
fn mac_hash_preserves_duplicates_and_rejects_corrupt_buckets() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE devices (addr macaddr8)", &mut catalog).unwrap();
    run(
        "INSERT INTO devices VALUES ('aabbccddeeff'),(NULL)",
        &mut catalog,
    )
    .unwrap();
    run("CREATE INDEX ON devices USING hash (addr)", &mut catalog).unwrap();
    run(
        "INSERT INTO devices VALUES ('aa:bb:cc:ff:fe:dd:ee:ff')",
        &mut catalog,
    )
    .unwrap();
    let index = &mut catalog.tables.get_mut("devices").unwrap().gin_indexes[0];
    let Key::Hash(bucket) = index.postings[0].0 else {
        panic!("expected MAC hash")
    };
    assert_eq!(
        *index.postings,
        [
            (Key::Hash(bucket), 0),
            (Key::Hash(bucket), 2),
            (Key::NullItem, 1)
        ]
    );
    Arc::make_mut(&mut index.postings)[0].0 = Key::Hash(!bucket);
    assert!(catalog.validate().is_err());
}

#[test]
fn posting_proof_requires_identical_rows_entries_and_extraction_options() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE items (a int, b int)", &mut catalog).unwrap();
    run("INSERT INTO items VALUES (1,2),(3,4)", &mut catalog).unwrap();
    run("CREATE INDEX lookup ON items USING hash (a)", &mut catalog).unwrap();
    let table = &catalog.tables["items"];
    let index = &table.gin_indexes[0];
    index.validate(table).unwrap();
    let cloned = table.clone();
    let cached = &cloned.gin_indexes[0];
    assert!(Arc::ptr_eq(&cached.postings, &index.postings));
    assert!(Arc::ptr_eq(
        cached.validated.get().unwrap(),
        index.validated.get().unwrap()
    ));
    cached.validate(&cloned).unwrap();

    let mut other = table.clone();
    other.rows = vec![
        vec![Value::Integer(0), Value::Integer(2)],
        table.rows[1].clone(),
    ]
    .into();
    assert!(index.validate(&other).is_err());
    let original = other.rows.snapshot().clone();
    other.rows.extend(vec![table.rows[0].clone()]);
    assert!(!Arc::ptr_eq(&original, other.rows.snapshot()));

    let mut changed = index.clone();
    changed.equality = Some(1);
    assert!(changed.validate(table).is_err());
    changed.equality = None;
    changed.column = 1;
    assert!(changed.validate(table).is_err());
    changed.column = 0;
    Arc::make_mut(&mut changed.postings).clear();
    assert!(changed.validate(table).is_err());
    index.validate(table).unwrap();

    let bytes = serde_json::to_vec(index).unwrap();
    let mut restored: Definition = serde_json::from_slice(&bytes).unwrap();
    assert!(restored.validated.get().is_none());
    restored.validate(table).unwrap();
    assert_eq!(serde_json::to_vec(&restored).unwrap(), bytes);
    Arc::make_mut(&mut restored.postings).clear();
    assert!(restored.validate(table).is_err());
}

#[test]
fn array_postings_separate_identical_keys_by_column() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE lists (a text[],b text[])", &mut catalog).unwrap();
    run(
        "INSERT INTO lists VALUES ('{same,same}','{same,same}')",
        &mut catalog,
    )
    .unwrap();
    run("CREATE INDEX ON lists USING gin (a,b)", &mut catalog).unwrap();
    run("INSERT INTO lists VALUES (NULL,'{}')", &mut catalog).unwrap();
    let table = catalog.tables.get_mut("lists").unwrap();
    let index = &mut table.gin_indexes[0];
    assert_eq!(index.postings.len(), 4);
    assert!(index.postings.contains(&(Key::lexeme("same"), 0)));
    assert!(
        index
            .postings
            .contains(&(Key::Additional(1, Box::new(Key::lexeme("same"))), 0))
    );
    index.additional[0] = 0;
    assert!(catalog.validate().is_err());
}
