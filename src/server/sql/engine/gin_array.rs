use super::*;
use crate::sql::array::Element;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
struct Word(String);

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
enum Key {
    Integer(i64),
    Hash(u32),
    // A thin pointer keeps existing array postings at their original size.
    Lexeme(Box<Word>),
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
    // Keep legacy GIN postings byte compatible when the method is absent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) hash: bool,
    postings: Vec<Posting>,
}

impl Definition {
    pub(super) fn enum_matches(
        &self,
        value: &crate::sql::enums::EnumValue,
    ) -> impl Iterator<Item = usize> + '_ {
        let key = enum_hash(value);
        let first = self.postings.partition_point(|(k, _)| *k < key);
        self.postings[first..]
            .iter()
            .take_while(move |(k, _)| *k == key)
            .map(|(_, pos)| *pos)
    }

    pub(super) fn build(
        name: String,
        columns: &[usize],
        table: &Table,
        hash: bool,
    ) -> Result<Self> {
        let &[column] = columns else {
            return Err(SqlError::new(
                "0A000",
                "posting index requires one supported column",
            ));
        };
        let mut index = Self {
            name,
            hash,
            column,
            postings: Vec::new(),
        };
        index.check_column(table)?;
        let mut budget = MAX_BYTES;
        index.postings = extract(column, &table.rows, 0, &mut budget)?;
        Ok(index)
    }

    fn check_column(&self, table: &Table) -> Result<()> {
        if self.name.is_empty() || self.name.len() > 63 || self.name.contains('\0') {
            return Err(limit("invalid stored posting index name"));
        }
        let ty = table.columns.get(self.column).map(|c| c.ty);
        if self.hash {
            if ty.is_some_and(Type::is_mac) || matches!(ty, Some(Type::Enum(_))) {
                return Ok(());
            }
            return Err(SqlError::new(
                "0A000",
                "hash indexes require a MAC address or enum column",
            ));
        }
        match ty {
            Some(Type::TsVector | Type::Array(Element::Int4 | Element::Int8)) => Ok(()),
            Some(Type::Int2 | Type::Int4 | Type::Int8) => Err(SqlError::new(
                "42704",
                "no default operator class for GIN on an integer",
            )),
            Some(_) => Err(SqlError::new(
                "0A000",
                "only integer array and tsvector GIN indexes are supported",
            )),
            None => Err(limit("invalid stored GIN column")),
        }
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.name.len()
            + self
                .postings
                .iter()
                .map(|(key, _)| key.bytes())
                .sum::<usize>()
    }

    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        self.check_column(table)?;
        let mut budget = MAX_BYTES;
        if self.postings != extract(self.column, &table.rows, 0, &mut budget)? {
            return Err(limit("invalid stored GIN or hash postings"));
        }
        Ok(())
    }

    pub(super) fn project_delta(&mut self, previous: usize, appended: usize) -> anyhow::Result<()> {
        // Every row has at least one posting, including empty and NULL items.
        let mut seen = vec![false; previous + appended];
        anyhow::ensure!(
            self.postings.windows(2).all(|p| p[0] < p[1]),
            "invalid GIN or hash posting order"
        );
        for &(_, row) in &self.postings {
            anyhow::ensure!(row < seen.len(), "invalid GIN or hash row position");
            seen[row] = true;
        }
        anyhow::ensure!(seen.into_iter().all(|v| v), "missing GIN or hash row");
        self.postings.retain_mut(|(_, row)| {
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
    column: usize,
    rows: &[Vec<Value>],
    offset: usize,
    available: &mut usize,
) -> Result<Vec<Posting>> {
    let mut postings = Vec::new();
    for (position, row) in rows.iter().enumerate() {
        let mut push = |key: Key| -> Result<()> {
            *available = available
                .checked_sub(key.bytes())
                .ok_or_else(|| limit("index posting memory limit exceeded"))?;
            postings.push((key, position + offset));
            Ok(())
        };
        match row.get(column) {
            Some(Value::Null) => push(Key::NullItem)?,
            Some(Value::Enum(value)) => push(enum_hash(value))?,
            Some(Value::Scalar(kind, text)) if Type::Scalar(*kind).is_mac() => {
                // Fixed FNV-1a buckets are stable across processes and WAL replay.
                // Retain every row position, including duplicates and collisions.
                let hash = text.bytes().fold(2166136261u32, |h, b| {
                    (h ^ u32::from(b)).wrapping_mul(16777619)
                });
                push(Key::Hash(hash))?;
            }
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
                        Value::Null => Key::NullElement,
                        _ => return Err(limit("invalid GIN array element")),
                    });
                }
                for key in keys {
                    push(key)?;
                }
            }
            _ => return Err(limit("invalid posting row")),
        }
    }
    postings.sort_unstable();
    Ok(postings)
}

// Finish all fallible work before changing any index in the table.
pub(super) fn append(table: &mut Table, rows: &[Vec<Value>], mut available: usize) -> Result<()> {
    let mut additions = Vec::with_capacity(table.gin_indexes.len());
    for index in &table.gin_indexes {
        let entries = extract(index.column, rows, table.rows.len(), &mut available)?;
        additions.push(entries);
    }
    for (index, entries) in table.gin_indexes.iter_mut().zip(additions) {
        index.postings.extend(entries);
        index.postings.sort_unstable();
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
        table.gin_indexes[0].postings,
        [
            (Key::Integer(-1), 3),
            (Key::Integer(4), 0),
            (Key::Integer(4), 3),
            (Key::NullElement, 0),
            (Key::EmptyItem, 1),
            (Key::NullItem, 2)
        ]
    );
    table.gin_indexes[0].postings[0].0 = Key::Integer(-2);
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
    let bytes = std::mem::size_of::<Posting>() * 2;
    assert_eq!(append(table, &rows, bytes - 1).unwrap_err().code, "54000");
    assert!(table.gin_indexes.iter().all(|i| i.postings.is_empty()));
    append(table, &rows, bytes).unwrap();
    assert!(
        table
            .gin_indexes
            .iter()
            .all(|i| i.postings == [(Key::NullItem, 0)])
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
        index.postings,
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
        index.postings,
        [
            (Key::Hash(bucket), 0),
            (Key::Hash(bucket), 2),
            (Key::NullItem, 1)
        ]
    );
    index.postings[0].0 = Key::Hash(!bucket);
    assert!(catalog.validate().is_err());
}
