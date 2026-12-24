use super::*;

pub(super) const MAX_INDEXES: usize = 1024;

impl Table {
    pub(super) fn index_names(&self) -> impl Iterator<Item = &String> {
        self.primary_key
            .iter()
            .map(|key| &key.name)
            .chain(self.unique_indexes.iter().map(|index| &index.name))
    }
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub(super) name: String,
    pub(super) columns: Vec<usize>,
    pub(super) nulls_not_distinct: bool,
}

impl Definition {
    pub(super) fn bytes(&self) -> usize {
        self.name.len() + self.columns.len() * std::mem::size_of::<usize>() + 64
    }

    pub(super) fn keys(&self, table: &Table) -> Result<primary_key::Keys> {
        if self.name.is_empty() || self.name.len() > 63 || self.name.contains('\0') {
            return Err(limit("invalid stored unique index name"));
        }
        let mut keys = primary_key::Keys::unique(
            self.columns.clone(),
            table.columns.len(),
            self.nulls_not_distinct,
        )?;
        for column in &self.columns {
            if table.columns[*column].ty == Type::Json {
                return Err(limit("unsupported stored unique index key type"));
            }
        }
        for row in &table.rows {
            keys.insert(row)?;
        }
        Ok(keys)
    }
}

#[test]
fn unique_null_policy_and_composite_keys() {
    let mut distinct = primary_key::Keys::unique(vec![0, 1], 2, false).unwrap();
    let mut equal = primary_key::Keys::unique(vec![0, 1], 2, true).unwrap();
    let nullable = [Value::Integer(1), Value::Null];
    distinct.insert(&nullable).unwrap();
    distinct.insert(&nullable).unwrap();
    equal.insert(&nullable).unwrap();
    assert_eq!(equal.insert(&nullable).unwrap_err().code, "23505");
    equal.insert(&[Value::Integer(2), Value::Null]).unwrap();
    let non_null = [Value::Integer(1), Value::Integer(2)];
    for keys in [&mut distinct, &mut equal] {
        keys.insert(&non_null).unwrap();
        assert_eq!(keys.insert(&non_null).unwrap_err().code, "23505");
    }
    let mut repeated = primary_key::Keys::unique(vec![0, 0], 1, false).unwrap();
    repeated.insert(&[Value::Integer(1)]).unwrap();
    assert_eq!(
        repeated.insert(&[Value::Integer(1)]).unwrap_err().code,
        "23505"
    );
}

#[test]
fn combined_key_budget_rejects_before_retention() {
    let mut first = primary_key::Keys::unique(vec![0], 1, true).unwrap();
    let mut second = primary_key::Keys::unique(vec![0], 1, true).unwrap();
    let mut retained = MAX_BYTES - 100;
    first
        .insert_budgeted(&[Value::Integer(1)], &mut retained)
        .unwrap();
    let before = retained;
    assert_eq!(
        second
            .insert_budgeted(&[Value::Integer(2)], &mut retained)
            .unwrap_err()
            .code,
        "54000"
    );
    assert_eq!(retained, before);
    assert_eq!(second.bytes(), 0);
}

#[test]
fn stored_indexes_enforce_batches_and_validate_recovery() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE indexed (a int,b int)", &mut catalog).unwrap();
    run(
        "INSERT INTO indexed VALUES (1,NULL),(1,NULL),(1,2)",
        &mut catalog,
    )
    .unwrap();
    catalog
        .tables
        .get_mut("indexed")
        .unwrap()
        .unique_indexes
        .push(Definition {
            name: "indexed_pair".into(),
            columns: vec![0, 1],
            nulls_not_distinct: false,
        });
    let oid = catalog.reserve_relation_oid().unwrap();
    catalog.relation_oids.insert("indexed_pair".into(), oid);
    catalog.validate().unwrap();
    let encoded = serde_json::to_vec(&catalog).unwrap();
    let mut restored: Catalog = serde_json::from_slice(&encoded).unwrap();
    restored.validate().unwrap();
    assert_eq!(
        run("INSERT INTO indexed VALUES (2,3),(1,2)", &mut restored)
            .err()
            .unwrap()
            .code,
        "23505"
    );
    assert_eq!(serde_json::to_vec(&restored).unwrap(), encoded);
    let copy = prepare_insert(
        RelationName::new(None, "indexed".into()),
        None,
        vec![],
        &restored,
        &[],
    )
    .unwrap()
    .with_copy_rows(
        vec![
            vec![Some("2".into()), Some("3".into())],
            vec![Some("2".into()), Some("3".into())],
        ],
        &restored,
    )
    .unwrap();
    assert_eq!(
        copy.execute_with_context(&mut restored, &[], EvaluationContext::default())
            .err()
            .unwrap()
            .code,
        "23505"
    );
    assert_eq!(serde_json::to_vec(&restored).unwrap(), encoded);
    run(
        "INSERT INTO indexed VALUES (NULL,2),(NULL,2)",
        &mut restored,
    )
    .unwrap();
    let mut corrupt = restored.clone();
    corrupt.tables.get_mut("indexed").unwrap().unique_indexes[0].nulls_not_distinct = true;
    assert_eq!(corrupt.validate().unwrap_err().code, "23505");
    corrupt = restored.clone();
    corrupt.tables.get_mut("indexed").unwrap().unique_indexes[0].columns = vec![2];
    assert!(corrupt.validate().is_err());
    corrupt = restored.clone();
    corrupt.relation_oids.remove("indexed_pair");
    assert!(corrupt.validate().is_err());
    run("DROP TABLE indexed", &mut restored).unwrap();
    assert!(!restored.relation_oids.contains_key("indexed_pair"));
    restored.validate().unwrap();
}
