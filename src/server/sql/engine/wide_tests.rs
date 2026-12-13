use super::*;
use crate::sql::parser;

fn run(sql: &str, catalog: &mut Catalog) -> Result<Output> {
    execute_with_context(parser::parse(sql)?, catalog, EvaluationContext::default())
}

#[test]
fn wide_schema_boundary_and_rejected_create_are_atomic() {
    let mut catalog = Catalog::default();
    for width in [64, 65, 85, 128, 129] {
        let cols = (0..width)
            .map(|i| format!("c{i} int"))
            .collect::<Vec<_>>()
            .join(",");
        let before = serde_json::to_value(&catalog).unwrap();
        let result = run(&format!("CREATE TABLE w{width} ({cols})"), &mut catalog);
        if width == 129 {
            assert_eq!(result.err().unwrap().code, "54000");
            assert_eq!(before, serde_json::to_value(&catalog).unwrap());
            run("CREATE TABLE w129 (n int)", &mut catalog).unwrap();
        } else {
            assert!(result.is_ok());
        }
    }
    let restored: Catalog =
        serde_json::from_value(serde_json::to_value(&catalog).unwrap()).unwrap();
    restored.validate().unwrap();
    let mut corrupt = serde_json::to_value(&catalog).unwrap();
    let column = corrupt["tables"]["w128"]["columns"][0].clone();
    corrupt["tables"]["w128"]["columns"]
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
    assert!(
        run(
            "SELECT a.c0 FROM wide AS a CROSS JOIN wide AS b",
            &mut catalog
        )
        .is_err()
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
