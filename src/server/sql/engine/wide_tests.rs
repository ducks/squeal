use super::*;
use crate::sql::parser;

fn run(sql: &str, catalog: &mut Catalog) -> Result<Output> {
    execute_with_context(parser::parse(sql)?, catalog, EvaluationContext::default())
}

#[test]
fn wide_schema_boundary_and_rejected_create_are_atomic() {
    let mut catalog = Catalog::default();
    for width in [64, 65, 85, 128, 129, 1600, 1601] {
        let cols = (0..width)
            .map(|i| format!("c{i} int"))
            .collect::<Vec<_>>()
            .join(",");
        let before = serde_json::to_value(&catalog).unwrap();
        let result = run(&format!("CREATE TABLE w{width} ({cols})"), &mut catalog);
        if width == 1601 {
            assert_eq!(result.err().unwrap().code, "54011");
            assert_eq!(before, serde_json::to_value(&catalog).unwrap());
            run("CREATE TABLE w1601 (n int)", &mut catalog).unwrap();
        } else {
            assert!(result.is_ok());
        }
    }
    let restored: Catalog =
        serde_json::from_value(serde_json::to_value(&catalog).unwrap()).unwrap();
    restored.validate().unwrap();
    let mut corrupt = serde_json::to_value(&catalog).unwrap();
    let column = corrupt["tables"]["w1600"]["columns"][0].clone();
    corrupt["tables"]["w1600"]["columns"]
        .as_array_mut()
        .unwrap()
        .push(column);
    assert!(
        serde_json::from_value::<Catalog>(corrupt)
            .unwrap()
            .validate()
            .is_err()
    );
}

#[test]
fn empty_table_metadata_cannot_bypass_catalog_budget() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE wide (n int)", &mut catalog).unwrap();
    assert!(catalog.metadata_bytes() >= std::mem::size_of::<Column>());
    catalog.tables.get_mut("wide").unwrap().columns[0].name = "x".repeat(MAX_BYTES);
    assert_eq!(catalog.validate().err().unwrap().code, "54000");
    assert!(run("CREATE TABLE additional (n int)", &mut catalog).is_err());
    assert!(!catalog.tables.contains_key("additional"));
}

#[test]
fn wide_snapshot_budget_is_exact_and_join_width_is_independent() {
    let mut catalog = Catalog::default();
    let cols = (0..85)
        .map(|i| format!("c{i} int DEFAULT {i}"))
        .collect::<Vec<_>>()
        .join(",");
    run(&format!("CREATE TABLE wide ({cols})"), &mut catalog).unwrap();
    run("INSERT INTO wide DEFAULT VALUES", &mut catalog).unwrap();
    let Statement::Select(select) = parser::parse("SELECT * FROM wide").unwrap() else {
        panic!()
    };
    let bytes = catalog
        .snapshot_for_select(&select, usize::MAX)
        .unwrap()
        .payload_bytes();
    assert!(catalog.snapshot_for_select(&select, bytes).is_ok());
    assert_eq!(
        catalog
            .snapshot_for_select(&select, bytes - 1)
            .err()
            .unwrap()
            .code,
        "54000"
    );
    assert_eq!(
        run(
            "SELECT a.c0, b.c84 FROM wide AS a CROSS JOIN wide AS b",
            &mut catalog
        )
        .unwrap()
        .rows,
        [vec![Value::Integer(0), Value::Integer(84)]]
    );
}

#[test]
fn wide_join_limits_remain_independent_of_projection_and_row_budgets() {
    let mut catalog = Catalog::default();
    let columns = (0..128)
        .map(|i| format!("c{i} text"))
        .collect::<Vec<_>>()
        .join(",");
    run(&format!("CREATE TABLE wide ({columns})"), &mut catalog).unwrap();
    run("CREATE TABLE extra (n int)", &mut catalog).unwrap();
    for sources in [
        "wide a,wide b,wide c,wide d",
        "wide a CROSS JOIN wide b CROSS JOIN wide c CROSS JOIN wide d",
        "wide a JOIN wide b ON true JOIN wide c ON true JOIN wide d ON true",
    ] {
        let sql = format!("SELECT a.c0,d.c127 FROM {sources}");
        assert!(run(&sql, &mut catalog).unwrap().rows.is_empty());
        assert_eq!(
            run(&format!("SELECT * FROM {sources}"), &mut catalog)
                .unwrap()
                .columns
                .len(),
            512
        );
        assert_eq!(
            run(&format!("SELECT *,1 FROM {sources}"), &mut catalog)
                .err()
                .unwrap()
                .code,
            "54000"
        );
        for suffix in [",extra e", " JOIN extra e ON true", " CROSS JOIN extra e"] {
            assert_eq!(
                run(
                    &format!("SELECT 1 FROM {sources}{suffix} LIMIT 0"),
                    &mut catalog
                )
                .err()
                .unwrap()
                .code,
                "54000"
            );
        }
    }
    run("INSERT INTO wide DEFAULT VALUES", &mut catalog).unwrap();
    let Statement::Select(select) =
        parser::parse("SELECT a.c0,d.c127 FROM wide a,wide b,wide c,wide d").unwrap()
    else {
        panic!()
    };
    let snapshot = catalog.snapshot_for_select(&select, MAX_BYTES).unwrap();
    assert!(
        catalog
            .snapshot_for_select(&select, snapshot.payload_bytes() - 1)
            .is_err()
    );
    assert_eq!(
        prepare_select(select, snapshot.catalog())
            .unwrap()
            .execute()
            .unwrap()
            .rows,
        [vec![Value::Null, Value::Null]]
    );
    let table = catalog.tables.get_mut("wide").unwrap();
    table.rows = vec![vec![Value::Text("x".repeat(4096)); 128]; 4].into();
    catalog.validate().unwrap();
    assert_eq!(
        run(
            "SELECT 1 FROM wide a,wide b,wide c,wide d LIMIT 1",
            &mut catalog
        )
        .err()
        .unwrap()
        .code,
        "54000"
    );
    catalog.tables.get_mut("wide").unwrap().rows = vec![vec![Value::Null; 128]; 101].into();
    catalog.validate().unwrap();
    assert_eq!(
        run(
            "SELECT 1 FROM wide a JOIN wide b ON true LIMIT 1",
            &mut catalog
        )
        .err()
        .unwrap()
        .code,
        "54000"
    );
}

#[test]
fn wide_row_payload_still_hits_catalog_budget_atomically() {
    let mut catalog = Catalog::default();
    let cols = (0..128)
        .map(|i| format!("c{i} text"))
        .collect::<Vec<_>>()
        .join(",");
    run(&format!("CREATE TABLE wide ({cols})"), &mut catalog).unwrap();
    // A valid catalog near the value budget makes the next real insert overflow.
    let row = vec![Value::Text("x".repeat(4096)); 128];
    let table = catalog.tables.get_mut("wide").unwrap();
    table.rows.extend(vec![row; 63]);
    catalog.validate().unwrap();
    let values = (0..128)
        .map(|_| format!("'{}'", "x".repeat(4096)))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        run(&format!("INSERT INTO wide VALUES ({values})"), &mut catalog)
            .err()
            .unwrap()
            .code,
        "54000"
    );
    assert_eq!(catalog.tables["wide"].rows.len(), 63);
    catalog.validate().unwrap();
}
