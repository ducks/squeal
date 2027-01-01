use super::*;
use anyhow::{Result as StorageResult, ensure};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CatalogDelta {
    pub base_sequence: u64,
    catalog: Catalog,
    rows: BTreeMap<String, RowChange>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum RowChange {
    Keep {
        expected_rows: usize,
    },
    Append {
        expected_rows: usize,
        values: rows::Rows,
    },
    Replace {
        values: rows::Rows,
    },
}

// SQL equality intentionally equates distinct stored representations, including
// signed zero, NaN payloads and JSONB numeric scales. WAL must preserve them.
pub(super) fn stored_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Float4(a), Value::Float4(b)) => a.bits() == b.bits(),
        (Value::Float8(a), Value::Float8(b)) => a.bits() == b.bits(),
        (Value::Halfvec(a), Value::Halfvec(b)) => a.encode() == b.encode(),
        (Value::Vector(a), Value::Vector(b)) => a.encode() == b.encode(),
        (Value::MultiRange(a), Value::MultiRange(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| stored_equal(x, y))
        }
        (Value::Range(a), Value::Range(b)) => {
            a.kind == b.kind && a.output(Default::default()) == b.output(Default::default())
        }
        (Value::Numeric(a), Value::Numeric(b)) => a.output() == b.output(),
        (Value::TsQuery(a), Value::TsQuery(b)) => a.0 == b.0 && a.1 == b.1,
        (Value::Array(a), Value::Array(b)) => {
            a.element == b.element
                && a.dimensions == b.dimensions
                && a.values.len() == b.values.len()
                && a.values
                    .iter()
                    .zip(&b.values)
                    .all(|(a, b)| stored_equal(a, b))
        }
        (Value::Jsonb(a), Value::Jsonb(b)) => {
            super::super::jsonb::output(a) == super::super::jsonb::output(b)
        }
        _ => left == right,
    }
}

impl Catalog {
    pub(crate) fn snapshot_size(&self) -> StorageResult<usize> {
        self.delta_from(self, 0).snapshot_size(self)
    }

    pub(crate) fn delta_from(&self, before: &Self, base_sequence: u64) -> CatalogDelta {
        let mut catalog = self.clone();
        let mut changes = BTreeMap::new();
        for (name, table) in &self.tables {
            let previous = before.tables.get(name).filter(|_| {
                self.relation_oids.contains_key(name)
                    && self.relation_oids.get(name) == before.relation_oids.get(name)
            });
            let change = match previous {
                Some(previous) if table.rows.shares_storage(&previous.rows) => RowChange::Keep {
                    expected_rows: previous.rows.len(),
                },
                Some(previous)
                    if table.rows.len() >= previous.rows.len()
                        && table.rows.iter().zip(previous.rows.iter()).all(|(a, b)| {
                            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| stored_equal(a, b))
                        }) =>
                {
                    RowChange::Append {
                        expected_rows: previous.rows.len(),
                        values: table.rows[previous.rows.len()..].to_vec().into(),
                    }
                }
                _ => RowChange::Replace {
                    values: table.rows.clone(),
                },
            };
            changes.insert(name.clone(), change);
            catalog.tables.get_mut(name).expect("cloned table").rows = rows::Rows::default();
        }
        CatalogDelta {
            base_sequence,
            catalog,
            rows: changes,
        }
    }
}

impl CatalogDelta {
    pub(crate) fn snapshot_size(&self, catalog: &Catalog) -> StorageResult<usize> {
        let mut size = serde_json::to_vec(&self.catalog)?.len();
        for table in catalog.tables.values() {
            // Metadata already includes the empty array's two brackets.
            size = size
                .checked_add(table.rows.encoded_len()? - 2)
                .ok_or_else(|| anyhow::anyhow!("snapshot size overflow"))?;
        }
        Ok(size)
    }

    pub(crate) fn validate_shape(&self) -> StorageResult<()> {
        ensure!(
            self.rows.keys().eq(self.catalog.tables.keys()),
            "delta table operations mismatch"
        );
        let mut partial = self.catalog.clone();
        for (name, change) in &self.rows {
            let table = partial.tables.get_mut(name).expect("checked keys");
            ensure!(table.rows.is_empty(), "delta metadata contains rows");
            let previous = match change {
                RowChange::Keep { expected_rows } => {
                    ensure!(*expected_rows <= MAX_TABLE_ROWS, "invalid delta row count");
                    *expected_rows
                }
                RowChange::Append {
                    expected_rows,
                    values,
                } => {
                    ensure!(
                        *expected_rows <= MAX_TABLE_ROWS
                            && values.len() <= MAX_TABLE_ROWS - expected_rows,
                        "invalid delta append count"
                    );
                    table.rows = values.clone();
                    *expected_rows
                }
                RowChange::Replace { values } => {
                    table.rows = values.clone();
                    continue;
                }
            };
            if let Some(heap) = table.heap.take() {
                heap.validate(previous + table.rows.len())
                    .map_err(|e| anyhow::anyhow!("{}", e.message))?;
            }
            let mut brin = std::mem::take(&mut table.brin_indexes);
            for index in &mut brin {
                index.project_delta(previous, table)?;
            }
            table.brin_indexes = brin;
            for index in &mut table.gin_indexes {
                index.project_delta(previous, table.rows.len())?;
            }
            for index in &mut table.ordered_indexes {
                index.project_delta(previous, table.rows.len())?;
            }
        }
        // Parent rows can be in the predecessor. Check references after apply
        // reconstructs both sides, while still validating attachment metadata here.
        partial
            .validate_local()
            .map_err(|e| anyhow::anyhow!("invalid delta catalog: {}", e.message))
    }

    pub(crate) fn apply(self, before: &Catalog) -> StorageResult<Catalog> {
        self.validate_shape()?;
        let mut catalog = self.catalog;
        for (name, change) in self.rows {
            let values = match change {
                RowChange::Replace { values } => values,
                RowChange::Keep { expected_rows } | RowChange::Append { expected_rows, .. } => {
                    let previous = before
                        .tables
                        .get(&name)
                        .ok_or_else(|| anyhow::anyhow!("delta predecessor table missing"))?;
                    ensure!(
                        catalog.relation_oids.contains_key(&name)
                            && catalog.relation_oids.get(&name) == before.relation_oids.get(&name),
                        "delta predecessor relation identity mismatch"
                    );
                    ensure!(
                        previous.rows.len() == expected_rows,
                        "delta predecessor row count mismatch"
                    );
                    let mut values = previous.rows.clone();
                    if let RowChange::Append {
                        values: appended, ..
                    } = change
                    {
                        values.extend(appended.to_vec());
                    }
                    values
                }
            };
            catalog.tables.get_mut(&name).expect("checked keys").rows = values;
        }
        catalog
            .validate()
            .map_err(|e| anyhow::anyhow!("invalid replayed catalog: {}", e.message))?;
        Ok(catalog)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    #[test]
    fn snapshot_size_accounts_for_escaping_and_invalidates_only_changed_rows() {
        let mut catalog = Catalog::default();
        run(
            "CREATE TABLE payloads (n text, b bytea, j jsonb)",
            &mut catalog,
        )
        .unwrap();
        run(
            r#"INSERT INTO payloads VALUES ('é"', '\x00ff', '1.00')"#,
            &mut catalog,
        )
        .unwrap();
        let before = catalog.clone();
        for value in ["one", "two"] {
            let delta = catalog.delta_from(&before, 1);
            assert_eq!(
                delta.snapshot_size(&catalog).unwrap(),
                serde_json::to_vec(&catalog).unwrap().len()
            );
            run(
                &format!("INSERT INTO payloads VALUES ('{value}', NULL, NULL)"),
                &mut catalog,
            )
            .unwrap();
        }
        // A legal logical budget can exceed the record limit after escaping.
        catalog.tables.get_mut("payloads").unwrap().rows = vec![vec![
            Value::Text("\u{1}".repeat(23 * 1024 * 1024)),
            Value::Null,
            Value::Null,
        ]]
        .into();
        catalog.validate().unwrap();
        assert!(
            catalog
                .delta_from(&before, 2)
                .snapshot_size(&catalog)
                .unwrap()
                > 128 * 1024 * 1024
        );
    }

    #[test]
    fn delta_preserves_metadata_appends_and_recreated_tables() {
        let mut before = Catalog::default();
        run("CREATE TABLE items (n int)", &mut before).unwrap();
        run("INSERT INTO items VALUES (1)", &mut before).unwrap();
        let mut after = before.clone();
        run("INSERT INTO items VALUES (2)", &mut after).unwrap();
        let delta = after.delta_from(&before, 3);
        assert!(matches!(
            delta.rows["items"],
            RowChange::Append {
                expected_rows: 1,
                ..
            }
        ));
        let decoded: CatalogDelta =
            serde_json::from_slice(&serde_json::to_vec(&delta).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_vec(&decoded.apply(&before).unwrap()).unwrap(),
            serde_json::to_vec(&after).unwrap()
        );
        run("DROP TABLE items", &mut after).unwrap();
        run("CREATE TABLE items (n int)", &mut after).unwrap();
        assert!(matches!(
            after.delta_from(&before, 4).rows["items"],
            RowChange::Replace { .. }
        ));
    }

    #[test]
    fn delta_comparison_preserves_float_bits_halfvec_bits_and_jsonb_scale() {
        let mut real_before = Catalog::default();
        run("CREATE TABLE reals (n real)", &mut real_before).unwrap();
        run("INSERT INTO reals VALUES ('-0')", &mut real_before).unwrap();
        let mut real_after = real_before.clone();
        real_after.tables.get_mut("reals").unwrap().rows = vec![vec![Value::Float4(
            super::super::super::float4::Float4::new(0.0),
        )]]
        .into();
        assert!(matches!(
            real_after.delta_from(&real_before, 1).rows["reals"],
            RowChange::Replace { .. }
        ));
        let mut before = Catalog::default();
        run("CREATE TABLE payloads (n float8, j jsonb)", &mut before).unwrap();
        run("INSERT INTO payloads VALUES ('-0', '1.00')", &mut before).unwrap();
        let mut after = before.clone();
        after.tables.get_mut("payloads").unwrap().rows = vec![vec![
            Value::Float8(super::super::super::float8::Float8::new(0.0)),
            before.tables["payloads"].rows[0][1].clone(),
        ]]
        .into();
        assert!(matches!(
            after.delta_from(&before, 1).rows["payloads"],
            RowChange::Replace { .. }
        ));

        let mut changed = before.tables["payloads"].rows.to_vec();
        changed[0][1] = run("SELECT '1.0'::jsonb", &mut after).unwrap().rows[0][0].clone();
        after.tables.get_mut("payloads").unwrap().rows = changed.into();
        assert!(matches!(
            after.delta_from(&before, 1).rows["payloads"],
            RowChange::Replace { .. }
        ));

        let mut before = Catalog::default();
        run("CREATE EXTENSION vector", &mut before).unwrap();
        run("CREATE TABLE half_payloads (v halfvec)", &mut before).unwrap();
        run("INSERT INTO half_payloads VALUES ('[-0]')", &mut before).unwrap();
        let mut after = before.clone();
        after.tables.get_mut("half_payloads").unwrap().rows =
            run("SELECT '[0]'::halfvec", &mut before)
                .unwrap()
                .rows
                .into();
        let delta = after.delta_from(&before, 1);
        assert!(matches!(
            delta.rows["half_payloads"],
            RowChange::Replace { .. }
        ));
        let decoded: CatalogDelta =
            serde_json::from_slice(&serde_json::to_vec(&delta).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_vec(&decoded.apply(&before).unwrap()).unwrap(),
            serde_json::to_vec(&after).unwrap()
        );
    }
}
