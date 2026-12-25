use super::*;
use crate::sql::array::Element;

#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize,
)]
enum Key {
    Integer(i64),
    NullElement,
    EmptyArray,
    NullArray,
}

type Posting = (Key, usize);

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub(super) name: String,
    column: usize,
    postings: Vec<Posting>,
}

impl Definition {
    pub(super) fn build(name: String, columns: &[usize], table: &Table) -> Result<Self> {
        let &[column] = columns else {
            return Err(SqlError::new("0A000", "GIN requires one array column"));
        };
        let mut index = Self {
            name,
            column,
            postings: Vec::new(),
        };
        index.check_column(table)?;
        index.postings = extract(column, &table.rows, 0, MAX_BYTES)?;
        Ok(index)
    }

    fn check_column(&self, table: &Table) -> Result<()> {
        if self.name.is_empty() || self.name.len() > 63 || self.name.contains('\0') {
            return Err(limit("invalid stored GIN index name"));
        }
        match table.columns.get(self.column).map(|c| c.ty) {
            Some(Type::Array(Element::Int4 | Element::Int8)) => Ok(()),
            Some(Type::Int2 | Type::Int4 | Type::Int8) => Err(SqlError::new(
                "42704",
                "no default operator class for GIN on an integer",
            )),
            Some(_) => Err(SqlError::new(
                "0A000",
                "only integer array GIN indexes are supported",
            )),
            None => Err(limit("invalid stored GIN column")),
        }
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.name.len()
            + std::mem::size_of_val(self.postings.as_slice())
    }

    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        self.check_column(table)?;
        if self.postings != extract(self.column, &table.rows, 0, MAX_BYTES)? {
            return Err(limit("invalid stored GIN postings"));
        }
        Ok(())
    }

    pub(super) fn project_delta(&mut self, previous: usize, appended: usize) -> anyhow::Result<()> {
        // Every row has at least one posting, including empty and NULL arrays.
        let mut seen = vec![false; previous + appended];
        anyhow::ensure!(
            self.postings.windows(2).all(|p| p[0] < p[1]),
            "invalid GIN posting order"
        );
        for &(_, row) in &self.postings {
            anyhow::ensure!(row < seen.len(), "invalid GIN row position");
            seen[row] = true;
        }
        anyhow::ensure!(seen.into_iter().all(|v| v), "missing GIN row");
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

fn extract(
    column: usize,
    rows: &[Vec<Value>],
    offset: usize,
    available: usize,
) -> Result<Vec<Posting>> {
    let mut postings = Vec::new();
    let mut keys = BTreeSet::new();
    for (position, row) in rows.iter().enumerate() {
        keys.clear();
        match row.get(column) {
            Some(Value::Null) => {
                keys.insert(Key::NullArray);
            }
            Some(Value::Array(array)) if array.values.is_empty() => {
                keys.insert(Key::EmptyArray);
            }
            Some(Value::Array(array)) => {
                for value in &array.values {
                    keys.insert(match value {
                        Value::Integer(n) => Key::Integer(*n),
                        Value::Null => Key::NullElement,
                        _ => return Err(limit("invalid GIN array element")),
                    });
                }
            }
            _ => return Err(limit("invalid GIN array row")),
        }
        if postings.len() + keys.len() > available / std::mem::size_of::<Posting>() {
            return Err(limit("GIN posting memory limit exceeded"));
        }
        postings.extend(keys.iter().map(|&key| (key, position + offset)));
    }
    postings.sort_unstable();
    Ok(postings)
}

// Finish all fallible work before changing any index in the table.
pub(super) fn append(table: &mut Table, rows: &[Vec<Value>], mut available: usize) -> Result<()> {
    let mut additions = Vec::with_capacity(table.gin_indexes.len());
    for index in &table.gin_indexes {
        let entries = extract(index.column, rows, table.rows.len(), available)?;
        available -= std::mem::size_of_val(entries.as_slice());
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
            (Key::EmptyArray, 1),
            (Key::NullArray, 2)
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
            .all(|i| i.postings == [(Key::NullArray, 0)])
    );
}
