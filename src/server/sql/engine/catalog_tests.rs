use super::*;
use crate::sql::{PreparedStatement, parser, run};

fn select(sql: &str) -> Select {
    let Statement::Select(select) = parser::parse(sql).unwrap() else {
        panic!("test requires a SELECT");
    };
    select
}

#[test]
fn builtins_describe_real_types_without_becoming_stored_tables() {
    let mut catalog = Catalog::default();
    let rows = run(
        "SELECT oid, typname, typinput, typtype FROM pg_type WHERE oid IN (16, 2275) ORDER BY oid",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        rows.columns
            .iter()
            .map(|column| column.ty)
            .collect::<Vec<_>>(),
        [Type::Oid, Type::Name, Type::Regproc, Type::Char]
    );
    assert_eq!(
        rows.rows,
        [
            vec![
                Value::Integer(16),
                Value::Text("bool".into()),
                Value::Procedure(1242),
                Value::Byte(b'b')
            ],
            vec![
                Value::Integer(2275),
                Value::Text("cstring".into()),
                Value::Procedure(2292),
                Value::Byte(b'p')
            ],
        ]
    );
    assert!(
        run("SELECT * FROM pg_range", &mut catalog)
            .unwrap()
            .rows
            .is_empty()
    );
    assert!(catalog.tables.is_empty());
    assert_eq!(
        serde_json::to_value(&catalog).unwrap(),
        serde_json::json!({"tables": {}})
    );
    catalog.validate().unwrap();
}

#[test]
fn builtin_writes_fail_before_execution_and_leave_metadata_intact() {
    let mut catalog = Catalog::default();
    let before = run(
        "SELECT oid, typname FROM pg_type ORDER BY oid",
        &mut catalog,
    )
    .unwrap()
    .rows;
    for sql in [
        "CREATE TABLE pg_type (n int)",
        "CREATE TABLE pg_range (n int)",
        "DROP TABLE pg_type",
        "DROP TABLE pg_range",
        "INSERT INTO pg_type (oid) VALUES (999)",
        "INSERT INTO pg_range (rngtypid, rngsubtype) VALUES (999, 23)",
    ] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "0A000", "{sql}");
        assert_eq!(
            PreparedStatement::prepare(parser::parse(sql).unwrap(), &catalog, &[])
                .err()
                .unwrap()
                .code,
            "0A000",
            "{sql}",
        );
    }
    assert_eq!(
        run(
            "SELECT oid, typname FROM pg_type ORDER BY oid",
            &mut catalog
        )
        .unwrap()
        .rows,
        before
    );
    assert!(catalog.tables.is_empty());
    run("CREATE TABLE \"PG_TYPE\" (n int)", &mut catalog).unwrap();
    run("INSERT INTO \"PG_TYPE\" VALUES (7)", &mut catalog).unwrap();
    assert_eq!(
        run("SELECT n FROM \"PG_TYPE\"", &mut catalog).unwrap().rows,
        [vec![Value::Integer(7)]]
    );
}

#[test]
fn immutable_catalog_snapshots_do_not_clone_or_charge_global_rows() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE user_rows (n int)", &mut catalog).unwrap();
    run("INSERT INTO user_rows VALUES (1), (2)", &mut catalog).unwrap();
    let constant = select("SELECT 1");
    let builtin = select("SELECT typname FROM pg_type");
    let aliases =
        select("SELECT a.typname, b.typname FROM pg_type AS a JOIN pg_type AS b ON a.oid = b.oid");
    let user = select("SELECT n FROM user_rows");
    let mixed = select("SELECT u.n, t.typname FROM user_rows AS u JOIN pg_type AS t ON t.oid = 23");
    let header_bytes = catalog
        .snapshot_for_select(&constant, 1 << 20)
        .unwrap()
        .payload_bytes();
    for syntax in [&builtin, &aliases] {
        let snapshot = catalog.snapshot_for_select(syntax, header_bytes).unwrap();
        assert_eq!(snapshot.payload_bytes(), header_bytes);
        assert!(snapshot.catalog().tables.is_empty());
        snapshot.catalog().validate().unwrap();
        assert!(
            !prepare_select(syntax.clone(), snapshot.catalog())
                .unwrap()
                .execute()
                .unwrap()
                .rows
                .is_empty()
        );
    }
    let user_snapshot = catalog.snapshot_for_select(&user, 1 << 20).unwrap();
    let bytes = user_snapshot.payload_bytes();
    let mixed_snapshot = catalog.snapshot_for_select(&mixed, bytes).unwrap();
    assert_eq!(mixed_snapshot.payload_bytes(), bytes);
    assert_eq!(mixed_snapshot.catalog().tables.len(), 1);
    assert!(mixed_snapshot.inner.references_table("user_rows"));
    assert!(!mixed_snapshot.inner.references_table("pg_type"));
    assert_eq!(
        catalog
            .snapshot_for_select(&mixed, bytes - 1)
            .err()
            .unwrap()
            .code,
        "54000"
    );
    run("INSERT INTO user_rows VALUES (3)", &mut catalog).unwrap();
    assert_eq!(
        prepare_select(mixed, mixed_snapshot.catalog())
            .unwrap()
            .execute()
            .unwrap()
            .rows
            .len(),
        2
    );
}

#[test]
fn stored_catalog_collisions_fail_closed_even_for_empty_tables() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE ordinary (n int)", &mut catalog).unwrap();
    let ordinary = serde_json::to_value(&catalog).unwrap();
    for reserved in ["pg_type", "pg_range"] {
        let mut table = ordinary["tables"]["ordinary"].clone();
        table["columns"][0]["qualifier"] = reserved.into();
        let mut data = serde_json::json!({"tables": {}});
        data["tables"][reserved] = table;
        let invalid: Catalog = serde_json::from_value(data).unwrap();
        assert!(invalid.validate().is_err(), "{reserved}");
    }
}
