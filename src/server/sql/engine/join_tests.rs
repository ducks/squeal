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
