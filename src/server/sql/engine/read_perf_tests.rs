use super::*;
use crate::sql::run;

fn integers(values: &[i64]) -> Vec<Vec<Value>> {
    values
        .iter()
        .map(|value| vec![Value::Integer(*value)])
        .collect()
}

#[test]
fn streaming_limit_preserves_projection_filter_and_offset_error_order() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE reads (id int, raw text)", &mut catalog).unwrap();
    run(
        "INSERT INTO reads VALUES (1,'7'), (2,'bad'), (3,'9')",
        &mut catalog,
    )
    .unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    assert_eq!(
        run("SELECT raw::int FROM reads LIMIT 1", &mut catalog)
            .unwrap()
            .rows,
        integers(&[7])
    );
    assert_eq!(
        run(
            "SELECT id FROM reads WHERE raw::int = 7 LIMIT 1",
            &mut catalog
        )
        .unwrap()
        .rows,
        integers(&[1])
    );
    assert_eq!(
        run(
            "SELECT raw::int FROM reads WHERE id = 1 ORDER BY id",
            &mut catalog
        )
        .unwrap()
        .rows,
        integers(&[7])
    );
    for sql in [
        "SELECT raw::int FROM reads LIMIT 1 OFFSET 2",
        "SELECT raw::int FROM reads ORDER BY id LIMIT 1",
        "SELECT id FROM reads ORDER BY raw::int LIMIT 1",
        "SELECT DISTINCT raw::int FROM reads LIMIT 1",
    ] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "22P02", "{sql}");
    }
    assert!(
        run(
            "SELECT raw::int FROM reads WHERE raw::int = 7 ORDER BY id LIMIT 0",
            &mut catalog
        )
        .unwrap()
        .rows
        .is_empty()
    );
    assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
}

#[test]
fn ordering_keeps_source_ties_and_distinct_null_semantics_without_mutation() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE reads (id int, bucket int, enabled bool)",
        &mut catalog,
    )
    .unwrap();
    run("INSERT INTO reads VALUES (3,1,true), (1,1,NULL), (2,2,false), (4,NULL,true), (5,NULL,NULL)", &mut catalog).unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    assert_eq!(
        run("SELECT id FROM reads ORDER BY bucket", &mut catalog)
            .unwrap()
            .rows,
        integers(&[3, 1, 2, 4, 5])
    );
    assert_eq!(
        run("SELECT id FROM reads ORDER BY bucket DESC", &mut catalog)
            .unwrap()
            .rows,
        integers(&[4, 5, 2, 3, 1])
    );
    assert_eq!(
        run(
            "SELECT id FROM reads ORDER BY bucket LIMIT 2 OFFSET 1",
            &mut catalog
        )
        .unwrap()
        .rows,
        integers(&[1, 2])
    );
    assert_eq!(
        run(
            "SELECT DISTINCT bucket FROM reads ORDER BY bucket",
            &mut catalog
        )
        .unwrap()
        .rows,
        vec![
            vec![Value::Integer(1)],
            vec![Value::Integer(2)],
            vec![Value::Null]
        ]
    );
    assert_eq!(
        run(
            "SELECT DISTINCT bucket FROM reads ORDER BY bucket LIMIT 1 OFFSET 1",
            &mut catalog
        )
        .unwrap()
        .rows,
        integers(&[2])
    );
    assert_eq!(
        run(
            "SELECT id FROM reads WHERE enabled ORDER BY id",
            &mut catalog
        )
        .unwrap()
        .rows,
        integers(&[3, 4])
    );
    assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
}

#[test]
fn candidate_row_limit_applies_before_filters_and_nonzero_limits() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE candidates (id int)", &mut catalog).unwrap();
    catalog.tables.get_mut("candidates").unwrap().rows =
        integers(&(0..MAX_ROWS as i64).collect::<Vec<_>>()).into();
    assert_eq!(
        run("SELECT id FROM candidates LIMIT 1", &mut catalog)
            .unwrap()
            .rows,
        integers(&[0])
    );
    // Construct an over-budget internal source deliberately. SQL insertion and
    // recovery validation already reject this shape before ordinary execution.
    catalog
        .tables
        .get_mut("candidates")
        .unwrap()
        .rows
        .extend(vec![vec![Value::Integer(MAX_ROWS as i64)]]);
    for sql in [
        "SELECT id FROM candidates LIMIT 1",
        "SELECT id FROM candidates WHERE false LIMIT 1",
    ] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "54000", "{sql}");
    }
    assert!(
        run("SELECT id FROM candidates LIMIT 0", &mut catalog)
            .unwrap()
            .rows
            .is_empty()
    );
    assert_eq!(catalog.tables["candidates"].rows.len(), MAX_ROWS + 1);
}

#[test]
fn candidate_byte_budget_charges_unprojected_values_before_filtering() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE candidates (payload bytea)", &mut catalog).unwrap();
    // bytea accounts for its worst-case escaped representation. This keeps the
    // physical test allocation smaller while exercising the exact byte bound.
    let payload = vec![0; (MAX_BYTES - 24) / 4];
    assert_eq!(Value::Bytes(payload.clone()).bytes(), MAX_BYTES);
    catalog.tables.get_mut("candidates").unwrap().rows = vec![vec![Value::Bytes(payload)]].into();
    assert_eq!(
        run("SELECT 1 FROM candidates LIMIT 1", &mut catalog)
            .unwrap()
            .rows,
        integers(&[1])
    );
    catalog.tables.get_mut("candidates").unwrap().rows =
        vec![vec![Value::Bytes(vec![0; (MAX_BYTES - 24) / 4 + 1])]].into();
    for sql in [
        "SELECT 1 FROM candidates LIMIT 1",
        "SELECT 1 FROM candidates WHERE false LIMIT 1",
    ] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "54000", "{sql}");
    }
    assert!(
        run("SELECT 1 FROM candidates LIMIT 0", &mut catalog)
            .unwrap()
            .rows
            .is_empty()
    );
}

#[test]
fn borrowed_reads_keep_prepared_snapshot_values_independent_of_live_writes() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE reads (id int)", &mut catalog).unwrap();
    run("INSERT INTO reads VALUES (2), (1), (NULL)", &mut catalog).unwrap();
    let Statement::Select(select) =
        crate::sql::parser::parse("SELECT id FROM reads ORDER BY id LIMIT 2").unwrap()
    else {
        panic!()
    };
    let snapshot = catalog.snapshot_for_select(&select, MAX_BYTES).unwrap();
    run("INSERT INTO reads VALUES (0)", &mut catalog).unwrap();
    assert_eq!(
        prepare_select(select, snapshot.catalog())
            .unwrap()
            .execute()
            .unwrap()
            .rows,
        integers(&[1, 2])
    );
    assert_eq!(
        run("SELECT id FROM reads ORDER BY id LIMIT 2", &mut catalog)
            .unwrap()
            .rows,
        integers(&[0, 1])
    );
    assert_eq!(catalog.tables["reads"].rows.len(), 4);
}
