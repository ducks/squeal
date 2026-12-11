use super::Value;
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

// Only append can mutate stored rows. Catalog clones and portals share immutable
// data until that append, and the logical budget never discounts shared storage.
#[derive(Clone, Default)]
pub(super) struct Rows(Arc<Data>);

#[derive(Clone, Default)]
struct Data {
    values: Vec<Vec<Value>>,
    bytes: usize,
    encoded_bytes: OnceLock<usize>,
}

impl Rows {
    pub(super) fn shares_storage(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub(super) fn bytes(&self) -> usize {
        self.0.bytes
    }

    pub(super) fn encoded_len(&self) -> serde_json::Result<usize> {
        if let Some(bytes) = self.0.encoded_bytes.get() {
            return Ok(*bytes);
        }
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
        serde_json::to_writer(&mut count, self)?;
        // Concurrent readers can only compute the same immutable length.
        let _ = self.0.encoded_bytes.set(count.0);
        Ok(count.0)
    }

    pub(super) fn extend(&mut self, values: Vec<Vec<Value>>) {
        if values.is_empty() {
            return;
        }
        let additional = payload_bytes(&values);
        let data = Arc::make_mut(&mut self.0);
        data.encoded_bytes.take();
        data.bytes = data.bytes.saturating_add(additional);
        data.values.extend(values);
    }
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
            bytes,
            encoded_bytes: OnceLock::new(),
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
