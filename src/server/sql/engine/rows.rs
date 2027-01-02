use super::{Column, Type, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

// Only append can mutate stored rows. Catalog clones and portals share immutable
// data until that append, and the logical budget never discounts shared storage.
#[derive(Clone, Default)]
pub(super) struct Rows(Arc<Data>);

type Composite = Vec<(usize, Vec<Value>)>;
type IntegerKeys = (Vec<usize>, Vec<Option<i64>>);

#[derive(Clone, Default)]
struct Data {
    values: Vec<Vec<Value>>,
    frozen: bool,
    bytes: usize,
    heap_tail: OnceLock<super::heap::Tail>,
    heap_prefix: Option<(usize, super::heap::Tail)>,
    encoded_bytes: OnceLock<usize>,
    encoded_prefix: Option<(usize, usize)>,
    validated: OnceLock<RowSchema>,
    snapshot: OnceLock<Arc<()>>,
    integer_keys: OnceLock<IntegerKeys>,
    composite: OnceLock<(Vec<usize>, Arc<Composite>)>,
    primary: OnceLock<(usize, Vec<(i64, usize)>)>,
    unique_positions: OnceLock<(Vec<usize>, Vec<usize>)>,
}

#[derive(Clone)]
struct RowSchema {
    names: Vec<(Option<String>, String)>,
    checks: BTreeMap<String, String>,
    types: Vec<Type>,
    not_null: BTreeSet<usize>,
}

impl Rows {
    pub(super) fn compact(&mut self) {
        // DELETE rebuilds live rows eagerly. Avoid copying a pinned portal snapshot.
        if let Some(data) = Arc::get_mut(&mut self.0) {
            data.values.shrink_to_fit();
            data.frozen = true;
        }
    }

    // Compaction proves visibility for the entire immutable snapshot. A
    // write or recovery discards the proof and resumes tuple rechecks.
    pub(super) fn frozen(&self) -> bool {
        self.0.frozen
    }

    // An identity independent of the allocation address. Proofs can keep this
    // alive without retaining the data or interfering with compaction.
    pub(super) fn snapshot(&self) -> &Arc<()> {
        self.0.snapshot.get_or_init(|| Arc::new(()))
    }

    pub(super) fn shares_storage(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub(super) fn bytes(&self) -> usize {
        self.0.bytes
    }

    pub(super) fn dense_allocation(&self, table: &super::Table) -> usize {
        self.0
            .heap_tail
            .get_or_init(|| {
                let (start, tail) = self.0.heap_prefix.unwrap_or_default();
                tail.extend(table, start)
            })
            .allocated()
    }

    pub(super) fn validation_matches(
        &self,
        columns: &[Column],
        not_null: &BTreeSet<usize>,
        checks: &BTreeMap<String, String>,
    ) -> bool {
        self.0.validated.get().is_some_and(|schema| {
            schema
                .types
                .iter()
                .copied()
                .eq(columns.iter().map(|column| column.ty))
                && &schema.not_null == not_null
                && &schema.checks == checks
                && schema
                    .names
                    .iter()
                    .zip(columns)
                    .all(|((q, n), c)| q == &c.qualifier && n == &c.name)
        })
    }

    pub(super) fn record_validation(
        &self,
        columns: &[Column],
        not_null: &BTreeSet<usize>,
        checks: &BTreeMap<String, String>,
    ) {
        // Retain at most one exact schema proof. A different schema takes the
        // full validation path; it cannot overwrite another reader's proof.
        let _ = self.0.validated.set(RowSchema {
            names: columns
                .iter()
                .map(|c| (c.qualifier.clone(), c.name.clone()))
                .collect(),
            checks: checks.clone(),
            types: columns.iter().map(|column| column.ty).collect(),
            not_null: not_null.clone(),
        });
    }

    pub(super) fn encoded_len(&self) -> serde_json::Result<usize> {
        if let Some(bytes) = self.0.encoded_bytes.get() {
            return Ok(*bytes);
        }
        let bytes = match self.0.encoded_prefix {
            Some((rows, prefix_bytes)) => {
                let suffix_bytes = encoded_len(&self.0.values[rows..])?;
                // Join two encoded arrays, removing one pair of brackets and
                // inserting a comma only when both sides contain rows.
                prefix_bytes
                    .checked_add(suffix_bytes)
                    .and_then(|n| n.checked_sub(2))
                    .and_then(|n| n.checked_add(usize::from(rows > 0 && rows < self.len())))
                    .ok_or_else(|| {
                        serde_json::Error::io(std::io::Error::other("encoded size overflow"))
                    })?
            }
            None => encoded_len(&self.0.values)?,
        };
        // Concurrent readers can only compute the same immutable length.
        let _ = self.0.encoded_bytes.set(bytes);
        Ok(bytes)
    }

    // Cache a single sorted integer key per immutable row snapshot. Changing
    // a key definition does not rewrite rows, so verify the column on reuse.
    // A covering primary key stores every datum. Preserve heap attribute order
    // inside each tuple so the executor can recheck the entire row comparison.
    pub(super) fn composite(&self, columns: &[usize]) -> Arc<Composite> {
        let build = || {
            let mut entries = self.iter().cloned().enumerate().collect::<Vec<_>>();
            entries.sort_unstable_by(|(_, a), (_, b)| {
                columns
                    .iter()
                    .map(|&i| {
                        let (Value::Integer(x), Value::Integer(y)) = (&a[i], &b[i]) else {
                            unreachable!("integer primary key")
                        };
                        x.cmp(y)
                    })
                    .find(|v| !v.is_eq())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            Arc::new(entries)
        };
        let (cached, entries) = self.0.composite.get_or_init(|| (columns.to_vec(), build()));
        if cached == columns {
            entries.clone()
        } else {
            build()
        }
    }

    pub(super) fn primary(&self, column: usize) -> std::borrow::Cow<'_, [(i64, usize)]> {
        let build = || {
            let mut entries: Vec<_> = self
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    let Value::Integer(n) = row[column] else {
                        unreachable!("validated integer primary key")
                    };
                    (n, i)
                })
                .collect();
            entries.sort_unstable();
            entries
        };
        let (cached, entries) = self.0.primary.get_or_init(|| (column, build()));
        if *cached == column {
            std::borrow::Cow::Borrowed(entries)
        } else {
            std::borrow::Cow::Owned(build())
        }
    }

    // As for the integer primary key, retain at most one permutation per
    // snapshot. Fixed-width strings compare without trailing padding.
    pub(super) fn unique_positions(&self, column: usize) -> std::borrow::Cow<'_, [usize]> {
        self.unique_key_positions(&[column])
    }
    pub(super) fn unique_key_positions(&self, columns: &[usize]) -> std::borrow::Cow<'_, [usize]> {
        let build = || {
            let mut positions: Vec<_> = (0..self.len()).collect();
            positions.sort_unstable_by(|&a, &b| {
                columns
                    .iter()
                    .map(|&column| {
                        let (x, y) = (&self[a][column], &self[b][column]);
                        match (x, y) {
                            (
                                Value::Scalar(crate::sql::discovery::Kind::Bpchar, l),
                                Value::Scalar(crate::sql::discovery::Kind::Bpchar, r),
                            ) => l.trim_end_matches(' ').cmp(r.trim_end_matches(' ')),
                            _ => crate::sql::order::compare(x, y),
                        }
                    })
                    .find(|o| !o.is_eq())
                    .unwrap_or_else(|| a.cmp(&b))
            });
            positions
        };
        let (cached, entries) = self
            .0
            .unique_positions
            .get_or_init(|| (columns.to_vec(), build()));
        if cached == columns {
            std::borrow::Cow::Borrowed(entries)
        } else {
            std::borrow::Cow::Owned(build())
        }
    }

    // A single default-order, unfiltered integer index per immutable snapshot.
    // Definitions with the same key slots have identical ordered key values.
    pub(super) fn integer_keys(
        &self,
        index: &super::ordered_index::Definition,
    ) -> std::borrow::Cow<'_, [Option<i64>]> {
        let build = || {
            index
                .positions
                .iter()
                .flat_map(|&pos| {
                    index.columns.iter().map(move |&col| match self[pos][col] {
                        Value::Integer(n) => Some(n),
                        Value::Null => None,
                        _ => unreachable!("validated integer keys"),
                    })
                })
                .collect::<Vec<_>>()
        };
        let (cols, entries) = self
            .0
            .integer_keys
            .get_or_init(|| (index.columns.to_vec(), build()));
        if cols.as_slice() == index.columns.as_ref() {
            std::borrow::Cow::Borrowed(entries)
        } else {
            std::borrow::Cow::Owned(build())
        }
    }

    pub(super) fn extend(&mut self, values: Vec<Vec<Value>>) {
        if values.is_empty() {
            return;
        }
        let additional = payload_bytes(&values);
        let data = Arc::make_mut(&mut self.0);
        // Append is the only mutation, so an already measured prefix remains
        // byte-for-byte identical. If no new measurement exists, keep the older
        // prefix until encoded_len measures all rows appended since it.
        if let Some(tail) = data.heap_tail.take() {
            data.heap_prefix = Some((data.values.len(), tail));
        }
        if let Some(bytes) = data.encoded_bytes.take() {
            data.encoded_prefix = Some((data.values.len(), bytes));
        }
        data.frozen = false;
        data.validated.take();
        data.snapshot.take();
        data.primary.take();
        data.composite.take();
        data.integer_keys.take();
        data.unique_positions.take();
        data.bytes = data.bytes.saturating_add(additional);
        data.values.extend(values);
    }
}

fn encoded_len(values: &[Vec<Value>]) -> serde_json::Result<usize> {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len())
                .ok_or_else(|| std::io::Error::other("encoded size overflow"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Counter(0);
    serde_json::to_writer(&mut count, values)?;
    Ok(count.0)
}

fn payload_bytes(values: &[Vec<Value>]) -> usize {
    values
        .iter()
        .flatten()
        .fold(0usize, |bytes, value| bytes.saturating_add(value.bytes()))
}

impl From<Vec<Vec<Value>>> for Rows {
    fn from(values: Vec<Vec<Value>>) -> Self {
        let bytes = payload_bytes(&values);
        Self(Arc::new(Data {
            values,
            frozen: false,
            bytes,
            heap_tail: OnceLock::new(),
            heap_prefix: None,
            encoded_bytes: OnceLock::new(),
            encoded_prefix: None,
            validated: OnceLock::new(),
            snapshot: OnceLock::new(),
            integer_keys: OnceLock::new(),
            primary: OnceLock::new(),
            composite: OnceLock::new(),
            unique_positions: OnceLock::new(),
        }))
    }
}

impl Deref for Rows {
    type Target = [Vec<Value>];

    fn deref(&self) -> &Self::Target {
        &self.0.values
    }
}

impl<'a> IntoIterator for &'a Rows {
    type Item = &'a Vec<Value>;
    type IntoIter = std::slice::Iter<'a, Vec<Value>>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

// The cache and sharing are memory-only. Existing row arrays stay byte-for-byte
// compatible on disk, and untrusted input always recomputes its budget.
impl serde::Serialize for Rows {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.values.serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Rows {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Vec::<Vec<Value>>::deserialize(deserializer).map(Self::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn primary_cache_is_lazy_and_isolated_across_appends_and_key_changes() {
        let mut catalog = Catalog::default();
        run(
            "CREATE TABLE t (id int PRIMARY KEY, other int)",
            &mut catalog,
        )
        .unwrap();
        run("INSERT INTO t VALUES (2,10),(1,20)", &mut catalog).unwrap();
        run(
            "EXPLAIN (COSTS OFF) SELECT id FROM t WHERE id=1",
            &mut catalog,
        )
        .unwrap();
        assert!(catalog.tables["t"].rows.0.primary.get().is_none());
        run("SELECT id FROM t WHERE id=1", &mut catalog).unwrap();
        let snapshot = catalog.tables["t"].rows.clone();
        assert_eq!(snapshot.0.primary.get().unwrap().1, [(1, 1), (2, 0)]);
        run("INSERT INTO t VALUES (3,30)", &mut catalog).unwrap();
        assert!(catalog.tables["t"].rows.0.primary.get().is_none());
        assert_eq!(snapshot.primary(0).as_ref(), [(1, 1), (2, 0)]);
        assert_eq!(
            catalog.tables["t"].rows.primary(0).as_ref(),
            [(1, 1), (2, 0), (3, 2)]
        );
        run("ALTER TABLE t DROP CONSTRAINT t_pkey", &mut catalog).unwrap();
        run("ALTER TABLE t ADD PRIMARY KEY (other)", &mut catalog).unwrap();
        let rows = run("SELECT id FROM t WHERE other=10", &mut catalog)
            .unwrap()
            .rows;
        assert_eq!(rows, [vec![Value::Integer(2)]]);
    }

    #[test]
    fn compact_reclaims_spare_capacity_without_replacing_snapshots() {
        let mut values = Vec::with_capacity(128);
        values.push(vec![Value::Integer(42)]);
        let mut rows = Rows::from(values);
        let size = rows.encoded_len().unwrap();
        let pinned = rows.clone();
        rows.compact();
        assert!(rows.shares_storage(&pinned));
        drop(pinned);
        rows.compact();
        assert_eq!(rows.0.values.capacity(), 1);
        assert_eq!(rows.encoded_len().unwrap(), size);
        assert_eq!(rows[0], [Value::Integer(42)]);
    }

    #[test]
    fn incremental_encoded_lengths_match_full_serialization_across_appends_and_forks() {
        let typed = run(
            "SELECT '1.00'::jsonb, '{1,NULL,2}'::int[], '-0'::float8",
            &mut Catalog::default(),
        )
        .unwrap()
        .rows;
        let batches = [
            vec![vec![Value::Text("é\n\u{1}\\\"".into())]],
            vec![vec![Value::Bytes(vec![0, 128, 255]), Value::Null]],
            typed,
            vec![],
            vec![vec![], vec![Value::Integer(i64::MIN)]],
        ];
        for warm_empty in [false, true] {
            let mut rows = Rows::default();
            if warm_empty {
                assert_eq!(rows.encoded_len().unwrap(), 2);
            }
            for (index, batch) in batches.iter().enumerate() {
                rows.extend(batch.clone());
                // Consecutive appends before a measurement must retain the
                // older exact prefix, including an initially empty prefix.
                if index % 2 == 0 {
                    assert_eq!(
                        rows.encoded_len().unwrap(),
                        serde_json::to_vec(&rows).unwrap().len()
                    );
                }
            }
            let snapshot = rows.clone();
            let original = serde_json::to_vec(&snapshot).unwrap();
            rows.extend(vec![vec![Value::Text("writer".into())]]);
            assert_eq!(
                rows.encoded_len().unwrap(),
                serde_json::to_vec(&rows).unwrap().len()
            );
            assert_eq!(snapshot.encoded_len().unwrap(), original.len());
            assert_eq!(serde_json::to_vec(&snapshot).unwrap(), original);
            let mut restored: Rows = serde_json::from_slice(&original).unwrap();
            restored.extend(vec![vec![Value::Text("restored".into())]]);
            assert_eq!(
                restored.encoded_len().unwrap(),
                serde_json::to_vec(&restored).unwrap().len()
            );
        }
    }

    #[test]
    fn append_preserves_shared_snapshot_and_its_budget() {
        let mut original = Rows::from(vec![vec![Value::Text("first".into()), Value::Null]]);
        let snapshot = original.clone();
        let first_bytes = payload_bytes(&original);
        original.extend(vec![vec![Value::Bytes(vec![0, 255]), Value::Integer(7)]]);
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot.bytes(), first_bytes);
        assert_eq!(original.len(), 2);
        assert_eq!(original.bytes(), payload_bytes(&original));
        // A later mutation of either branch must keep the other branch intact.
        let mut branch = snapshot.clone();
        branch.extend(vec![vec![Value::Text("other".into())]]);
        assert_eq!(snapshot.len(), 1);
        assert_eq!(original[1][0], Value::Bytes(vec![0, 255]));
        assert_eq!(branch.bytes(), payload_bytes(&branch));
    }

    #[test]
    fn storage_encoding_is_the_original_row_array_and_recomputes_bytes() {
        let values = vec![vec![
            Value::Null,
            Value::Text("é\\\"".into()),
            Value::Bytes(vec![0, 255]),
        ]];
        let encoded = serde_json::to_vec(&values).unwrap();
        let rows: Rows = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(rows.bytes(), payload_bytes(&values));
        assert_eq!(serde_json::to_vec(&rows).unwrap(), encoded);
        assert!(serde_json::from_str::<Rows>(r#"{"values":[],"bytes":0}"#).is_err());
    }

    #[test]
    fn failed_insert_and_discarded_catalog_leave_rows_and_budgets_unchanged() {
        let mut committed = Catalog::default();
        run(
            "CREATE TABLE items (id int NOT NULL, label text)",
            &mut committed,
        )
        .unwrap();
        run("INSERT INTO items VALUES (1, 'committed')", &mut committed).unwrap();
        let before = serde_json::to_vec(&committed).unwrap();
        let mut working = committed.clone();
        run("INSERT INTO items VALUES (2, 'working')", &mut working).unwrap();
        let working_before = serde_json::to_vec(&working).unwrap();
        assert!(
            run(
                "INSERT INTO items VALUES (3, 'staged'), (NULL, 'fails')",
                &mut working
            )
            .is_err()
        );
        assert_eq!(serde_json::to_vec(&working).unwrap(), working_before);
        assert_eq!(serde_json::to_vec(&committed).unwrap(), before);
        assert_eq!(
            working.tables["items"].rows.bytes(),
            payload_bytes(&working.tables["items"].rows)
        );
        drop(working);
        run(
            "INSERT INTO items VALUES (4, 'after rollback')",
            &mut committed,
        )
        .unwrap();
        assert_eq!(committed.tables["items"].rows.len(), 2);
        committed.validate().unwrap();
    }

    #[test]
    fn restored_payload_still_enforces_insert_budget_on_another_table() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE big (payload bytea)", &mut catalog).unwrap();
        run("CREATE TABLE small (id int)", &mut catalog).unwrap();
        catalog.tables.get_mut("big").unwrap().rows =
            vec![vec![Value::Bytes(vec![0; super::super::MAX_BYTES / 4])]].into();
        let mut restored: Catalog =
            serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
        assert_eq!(
            run("INSERT INTO small VALUES (1)", &mut restored)
                .err()
                .unwrap()
                .code,
            "54000"
        );
        assert!(restored.tables["small"].rows.is_empty());
        assert!(restored.validate().is_err());
    }
}
