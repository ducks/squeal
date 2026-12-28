use super::*;
use crate::sql::run;

#[test]
fn mixed_relation_boundary_is_atomic_and_recoverable() {
    let mut catalog = Catalog::default();
    for index in 0..MAX_RELATIONS {
        let sql = if index % 2 == 0 {
            format!("CREATE TABLE item{index}(v int DEFAULT {index})")
        } else {
            format!("CREATE SEQUENCE item{index}")
        };
        run(&sql, &mut catalog).unwrap();
    }
    catalog.validate().unwrap();
    run("ALTER TABLE item0 ADD PRIMARY KEY (v)", &mut catalog).unwrap();
    assert_eq!(catalog.relation_oids.len(), MAX_RELATIONS + 1);
    catalog.validate().unwrap();
    let before = serde_json::to_value(&catalog).unwrap();
    for sql in ["CREATE TABLE extra(v int)", "CREATE SEQUENCE extra"] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "54000");
        assert_eq!(serde_json::to_value(&catalog).unwrap(), before);
    }
    assert_eq!(
        run("CREATE TABLE item0(v int)", &mut catalog)
            .err()
            .unwrap()
            .code,
        "42P07"
    );
    let mut restored: Catalog = serde_json::from_value(before).unwrap();
    restored.validate().unwrap();
    run("INSERT INTO item0 VALUES (7)", &mut restored).unwrap();
    assert_eq!(
        run("INSERT INTO item0 VALUES (7)", &mut restored)
            .err()
            .unwrap()
            .code,
        "23505"
    );
    run("DROP SEQUENCE item1", &mut restored).unwrap();
    run("CREATE TABLE replacement(v int DEFAULT 42)", &mut restored).unwrap();
    run("INSERT INTO replacement DEFAULT VALUES", &mut restored).unwrap();
    assert_eq!(
        run("SELECT v FROM replacement", &mut restored)
            .unwrap()
            .rows,
        vec![vec![Value::Integer(42)]]
    );
    assert_eq!(
        restored.tables.len() + restored.sequences.len(),
        MAX_RELATIONS
    );
    restored.validate().unwrap();
}

#[test]
fn relation_count_headroom_does_not_relax_catalog_byte_budget() {
    let mut catalog = Catalog::default();
    for index in 0..300 {
        run(&format!("CREATE TABLE item{index}(v text)"), &mut catalog).unwrap();
    }
    // Recovery and later DDL must reject excess metadata even below the count cap.
    catalog.tables.get_mut("item0").unwrap().columns[0].name = "x".repeat(MAX_BYTES);
    assert_eq!(catalog.validate().err().unwrap().code, "54000");
    let before = serde_json::to_vec(&catalog).unwrap();
    for sql in ["CREATE TABLE extra(v int)", "CREATE SEQUENCE extra"] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "54000");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
}

#[test]
fn create_as_failure_keeps_relation_and_row_state() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE raw (n text)", &mut catalog).unwrap();
    run("INSERT INTO raw VALUES ('1'), ('invalid')", &mut catalog).unwrap();
    let before = serde_json::to_value(&catalog).unwrap();
    let err = run("CREATE TABLE copy AS SELECT n::int FROM raw", &mut catalog)
        .err()
        .unwrap();
    assert_eq!(err.code, "22P02");
    assert_eq!(serde_json::to_value(&catalog).unwrap(), before);
    run("CREATE TABLE copy AS SELECT * FROM raw", &mut catalog).unwrap();
    catalog.validate().unwrap();
}

#[test]
fn aggregate_budget_charges_shared_rows_for_each_table() {
    let mut catalog = Catalog::default();
    for name in ["a", "b", "c", "d"] {
        run(&format!("CREATE TABLE {name}(v text)"), &mut catalog).unwrap();
    }
    let payload = rows::Rows::from(vec![vec![Value::Text("x".repeat(256 * 1024))]; 96]);
    for name in ["a", "b", "c"] {
        catalog.tables.get_mut(name).unwrap().rows = payload.clone();
    }
    catalog.validate().unwrap();
    catalog.tables.get_mut("d").unwrap().rows = payload;
    assert_eq!(catalog.validate().err().unwrap().code, "54000");
}
