use super::*;

#[test]
fn left_join_null_rows_obey_row_and_payload_budgets() {
    let too_many = vec![vec![Value::Integer(1)]; MAX_ROWS + 1];
    assert_eq!(
        join_rows(
            too_many,
            &[],
            None,
            &[],
            Some(1),
            EvaluationContext::default()
        )
        .unwrap_err()
        .code,
        "54000"
    );
    let full_row = vec![Value::Text("x".repeat(MAX_BYTES - 24))];
    assert_eq!(
        join_rows(
            vec![full_row],
            &[],
            None,
            &[],
            Some(1),
            EvaluationContext::default()
        )
        .unwrap_err()
        .code,
        "54000"
    );
    let rows = vec![vec![Value::Integer(1)], vec![Value::Null]];
    assert_eq!(
        join_rows(rows, &[], None, &[], Some(2), EvaluationContext::default()).unwrap(),
        vec![
            vec![Value::Integer(1), Value::Null, Value::Null],
            vec![Value::Null, Value::Null, Value::Null],
        ]
    );
}

#[test]
fn large_integer_joins_keep_duplicates_and_nulls_bounded() {
    let mut catalog = Catalog::default();
    let run = |sql: &str, c: &mut Catalog| crate::sql::run(sql, c);
    run("CREATE TABLE keys (id int, tag int)", &mut catalog).unwrap();
    let values = (0..100)
        .map(|i| format!("({i},1)"))
        .collect::<Vec<_>>()
        .join(",");
    run(
        &format!("INSERT INTO keys VALUES {values},(0,2),(NULL,1)"),
        &mut catalog,
    )
    .unwrap();
    let rows = run(
        "SELECT a.id,b.tag FROM keys a LEFT JOIN keys b ON b.id=a.id",
        &mut catalog,
    )
    .unwrap()
    .rows;
    assert_eq!(rows.len(), 104);
    assert_eq!(rows[0], [Value::Integer(0), Value::Integer(1)]);
    assert_eq!(rows[1], [Value::Integer(0), Value::Integer(2)]);
    assert_eq!(rows[103], [Value::Null, Value::Null]);
    for (condition, expected) in [
        ("a.tag=b.tag AND b.id=a.id", 102),
        ("a.id<>a.tag AND b.id=a.id", 104),
        ("b.id=a.id AND a.id<>b.id", 102),
    ] {
        let sql = format!("SELECT a.id,b.tag FROM keys a LEFT JOIN keys b ON {condition}");
        let rows = run(&sql, &mut catalog).unwrap().rows;
        assert_eq!(rows.len(), expected, "{condition}");
        assert_eq!(rows.last().unwrap(), &[Value::Null, Value::Null]);
    }
    for condition in [
        "a.tag=b.tag AND a.id<>b.id",
        "a.tag=b.tag",
        "a.id=a.id",
        "a.id<b.id",
    ] {
        assert_eq!(
            run(
                &format!("SELECT 1 FROM keys a JOIN keys b ON {condition} LIMIT 1"),
                &mut catalog
            )
            .err()
            .unwrap()
            .code,
            "54000"
        );
    }
}

#[test]
fn membership_join_probes_preserve_order_duplicates_and_bounds() {
    let mut c = Catalog::default();
    let mut run = |sql: &str| crate::sql::run(sql, &mut c);
    run("CREATE TABLE groupset (id int, keys smallint[])").unwrap();
    run("CREATE TABLE members (id int, n smallint)").unwrap();
    run("INSERT INTO groupset VALUES (1,'{2,1,2,NULL}'),(2,NULL),(3,'{}')").unwrap();
    run("INSERT INTO members VALUES (1,1),(1,2),(1,1),(1,NULL)").unwrap();
    let filler = vec!["(9,9)"; 100].join(",");
    let groups = vec!["(8,'{1}')"; 100].join(",");
    run(&format!("INSERT INTO members VALUES {filler}")).unwrap();
    run(&format!("INSERT INTO groupset VALUES {groups}")).unwrap();
    let rows =
        run("SELECT g.id,m.n FROM groupset g LEFT JOIN members m ON m.id=g.id AND m.n=ANY(g.keys)")
            .unwrap()
            .rows;
    assert_eq!(rows.len(), 105);
    assert_eq!(rows[0][1], Value::Integer(1));
    assert_eq!(rows[1][1], Value::Integer(2));
    assert_eq!(rows[2][1], Value::Integer(1));
    assert_eq!(rows[3][1], Value::Null);
    assert_eq!(rows[4][1], Value::Null);
    let keys = vec!["9"; 100].join(",");
    let group = format!("(9,'{{{keys}}}')");
    let many = vec![group; 100].join(",");
    run(&format!("INSERT INTO groupset VALUES {many}")).unwrap();
    assert_eq!(
        run("SELECT 1 FROM groupset g JOIN members m ON m.n=ANY(g.keys) AND m.id=g.id LIMIT 1")
            .err()
            .unwrap()
            .code,
        "54000"
    );
}

#[test]
fn widening_join_keys_allow_safe_residuals_but_not_narrowing() {
    let mut catalog = Catalog::default();
    let mut run = |sql: &str| crate::sql::run(sql, &mut catalog);
    run("CREATE TABLE facts (id bigint, amount int)").unwrap();
    run("CREATE TABLE labels (id int, n smallint)").unwrap();
    let values = (0..100)
        .map(|i| format!("({i},{i})"))
        .collect::<Vec<_>>()
        .join(",");
    run(&format!(
        "INSERT INTO facts VALUES {values},(2147483648,1),(NULL,1)"
    ))
    .unwrap();
    run(&format!("INSERT INTO labels VALUES {values},(2,2)")).unwrap();
    for condition in ["f.id=l.id AND f.amount>0", "0<f.amount AND l.n=f.id"] {
        let sql = format!("SELECT f.id FROM facts f JOIN labels l ON {condition} ORDER BY f.id");
        let rows = run(&sql).unwrap().rows;
        assert_eq!(rows.len(), 100);
        assert_eq!(rows[1], rows[2]);
    }
    let sql = "SELECT f.id FROM facts f LEFT JOIN labels l ON f.id=l.id AND f.amount>0 WHERE l.id IS NULL";
    assert_eq!(run(sql).unwrap().rows.len(), 3);
    for condition in ["f.id::int=l.id", "f.id=l.id AND f.id::int>0"] {
        let sql = format!("SELECT f.id FROM facts f JOIN labels l ON {condition}");
        assert_eq!(run(&sql).err().unwrap().code, "54000");
    }
}

#[test]
fn large_catalog_join_filters_keys_without_expanding_the_cartesian_product() {
    let mut catalog = Catalog::default();
    let mut run = |sql: &str| crate::sql::run(sql, &mut catalog);
    for i in 0..100 {
        run(&format!("CREATE TABLE sample{i} (n int, label text)")).unwrap();
    }
    for filter in ["attname='n'", "'n'=attname", "attname='n'::name"] {
        let output = run(&format!("SELECT relname FROM pg_class c JOIN pg_attribute a ON (a.attrelid = c.oid AND {filter}) WHERE relname ~ '^sample'")).unwrap();
        assert_eq!(output.rows.len(), 100);
    }
}
