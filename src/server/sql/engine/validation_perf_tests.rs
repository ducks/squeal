use super::*;
use crate::sql::run;

fn seeded(sql_type: &str, value: &str) -> Catalog {
    let mut catalog = Catalog::default();
    run(
        &format!("CREATE TABLE items (value {sql_type})"),
        &mut catalog,
    )
    .unwrap();
    run(&format!("INSERT INTO items VALUES ({value})"), &mut catalog).unwrap();
    catalog.validate().unwrap();
    catalog
}

fn proven(catalog: &Catalog) -> bool {
    let table = &catalog.tables["items"];
    table
        .rows
        .validation_matches(&table.columns, &table.not_null, &table.checks)
}

#[test]
fn proof_requires_exact_types_typmods_and_row_width() {
    for (ty, value, replacement) in [
        ("int", "42", Type::Bool),
        ("varchar(5)", "'abcd'", Type::Varchar(Some(2))),
        (
            "timestamp(6)",
            "'2000-01-01 00:00:00.123456'",
            Type::Timestamp(Some(3)),
        ),
        ("bigint", "2147483648", Type::Int4),
    ] {
        let mut catalog = seeded(ty, value);
        assert!(proven(&catalog));
        catalog.tables.get_mut("items").unwrap().columns[0].ty = replacement;
        assert!(!proven(&catalog));
        assert_eq!(
            catalog.validate().unwrap_err().message,
            "stored value does not match column type"
        );
    }
    let mut catalog = seeded("int", "1");
    let table = catalog.tables.get_mut("items").unwrap();
    let mut extra = table.columns[0].clone();
    extra.name = "extra".into();
    table.columns.push(extra);
    assert!(!proven(&catalog));
    assert_eq!(
        catalog.validate().unwrap_err().message,
        "invalid stored row width"
    );
}

#[test]
fn proof_requires_exact_not_null_rules_and_append_invalidates_only_writer() {
    let mut catalog = seeded("int", "NULL");
    let table = catalog.tables.get_mut("items").unwrap();
    table.not_null.insert(0);
    table
        .not_null_names
        .as_mut()
        .unwrap()
        .insert(0, "items_value_not_null".into());
    assert!(!proven(&catalog));
    assert_eq!(
        catalog.validate().unwrap_err().message,
        "stored row violates NOT NULL constraint"
    );

    let catalog = seeded("int", "1");
    let mut working = catalog.clone();
    working
        .tables
        .get_mut("items")
        .unwrap()
        .rows
        .extend(vec![vec![Value::Text("bad".into())]]);
    assert!(proven(&catalog));
    assert!(!proven(&working));
    assert!(working.validate().is_err());
    assert!(!proven(&working));
    assert_eq!(catalog.tables["items"].rows.len(), 1);
    catalog.validate().unwrap();
}

#[test]
fn deserialization_never_restores_a_validation_proof() {
    let catalog = seeded("int", "1");
    let encoded = serde_json::to_vec(&catalog).unwrap();
    let restored: Catalog = serde_json::from_slice(&encoded).unwrap();
    assert!(!proven(&restored));
    restored.validate().unwrap();
    assert!(proven(&restored));
    assert_eq!(serde_json::to_vec(&restored).unwrap(), encoded);
    let mut corrupt = serde_json::to_value(&catalog).unwrap();
    corrupt["tables"]["items"]["rows"][0][0] = serde_json::json!({"Text":"wrong"});
    let corrupt: Catalog = serde_json::from_value(corrupt).unwrap();
    assert!(!proven(&corrupt));
    assert!(corrupt.validate().is_err());
}

#[test]
fn proofs_do_not_bypass_metadata_or_aggregate_budget_checks() {
    let mut catalog = seeded("text", "'small'");
    catalog.tables.get_mut("items").unwrap().columns[0]
        .name
        .clear();
    assert!(!proven(&catalog));
    assert_eq!(
        catalog.validate().unwrap_err().message,
        "invalid stored column"
    );

    let mut catalog = Catalog::default();
    run("CREATE TABLE items (value bytea)", &mut catalog).unwrap();
    run("CREATE TABLE others (value bytea)", &mut catalog).unwrap();
    let rows: rows::Rows = vec![vec![Value::Bytes(vec![0; MAX_BYTES / 5])]].into();
    catalog.tables.get_mut("items").unwrap().rows = rows.clone();
    catalog.validate().unwrap();
    assert!(proven(&catalog));
    // The second table shares proven values, but must pay their full logical
    // charge. No physically shared allocation may escape the catalog budget.
    catalog.tables.get_mut("others").unwrap().rows = rows.clone();
    catalog.validate().unwrap();
    // An ordered index visited after the first two payloads must charge
    // its derived directory against the same aggregate limit as INSERT.
    run("CREATE TABLE zkeys (key int)", &mut catalog).unwrap();
    run("INSERT INTO zkeys VALUES (1),(2)", &mut catalog).unwrap();
    run("CREATE INDEX key_idx ON zkeys (key)", &mut catalog).unwrap();
    catalog.validate().unwrap();
    run("CREATE TABLE third (value bytea)", &mut catalog).unwrap();
    catalog.tables.get_mut("third").unwrap().rows = rows.clone();
    catalog.validate().unwrap();
    run("CREATE TABLE fourth (value bytea)", &mut catalog).unwrap();
    catalog.tables.get_mut("fourth").unwrap().rows = rows;
    assert_eq!(
        catalog.validate().unwrap_err().message,
        "stored catalog exceeds memory budget"
    );
}
