use super::engine::{PreparedSelect, prepare_select_with_parameters};
use super::parser::{self, Statement};
use super::types::{SqlError, Type, Value};
use super::{Catalog, run};

fn prepare<'a>(
    query: &str,
    catalog: &'a Catalog,
    types: &[Type],
) -> Result<PreparedSelect<'a>, SqlError> {
    let Statement::Select(select) = parser::parse(query)? else {
        panic!("parameter test requires SELECT");
    };
    prepare_select_with_parameters(select, catalog, types)
}

#[test]
fn typed_parameters_describe_before_values_and_preserve_nulls() {
    let catalog = Catalog::default();
    let types = [Type::Bool, Type::Int4, Type::Int8, Type::Text];
    let plan = prepare(
        "SELECT $1 AS flag, $2 AS small, $3 AS big, $4 AS label, $2 AS again",
        &catalog,
        &types,
    )
    .unwrap();
    assert_eq!(plan.parameter_types(), &types);
    let description: Vec<_> = plan
        .describe()
        .into_iter()
        .map(|column| (column.name, column.ty.oid()))
        .collect();
    assert_eq!(
        description,
        vec![
            ("flag".into(), 16),
            ("small".into(), 23),
            ("big".into(), 20),
            ("label".into(), 25),
            ("again".into(), 23),
        ]
    );
    let output = plan
        .execute_with_parameters(&[
            Value::Bool(true),
            Value::Integer(i32::MIN as i64),
            Value::Integer(i64::MAX),
            Value::Null,
        ])
        .unwrap();
    assert_eq!(
        output.rows,
        vec![vec![
            Value::Bool(true),
            Value::Integer(i32::MIN as i64),
            Value::Integer(i64::MAX),
            Value::Null,
            Value::Integer(i32::MIN as i64),
        ]]
    );
    assert_eq!(
        prepare("SELECT $1, $2, $3, $4", &catalog, &types)
            .unwrap()
            .execute_with_parameters(&[Value::Null, Value::Null, Value::Null, Value::Null])
            .unwrap()
            .rows,
        vec![vec![Value::Null; 4]]
    );
    let metadata: Vec<_> = prepare("SELECT $1, $1::bigint", &catalog, &[Type::Int4])
        .unwrap()
        .describe()
        .into_iter()
        .map(|column| (column.name, column.ty.oid()))
        .collect();
    assert_eq!(metadata, vec![("?column?".into(), 23), ("int8".into(), 20)]);
}

#[test]
fn parameter_text_is_data_and_not_sql_syntax() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE parameter_guard (n int)", &mut catalog).unwrap();
    let hostile = "'; DROP TABLE parameter_guard; -- $2 café 東京".to_string();
    let output = prepare("SELECT $1 AS literal", &catalog, &[Type::Text])
        .unwrap()
        .execute_with_parameters(&[Value::Text(hostile.clone())])
        .unwrap();
    assert_eq!(output.rows, vec![vec![Value::Text(hostile)]]);
    assert!(run("SELECT * FROM parameter_guard", &mut catalog).is_ok());
    assert_eq!(
        run("SELECT '$1'::text", &mut catalog).unwrap().rows,
        vec![vec![Value::Text("$1".into())]]
    );
}

#[test]
fn parameter_references_and_declarations_are_bounded() {
    let catalog = Catalog::default();
    for (query, types, code) in [
        ("SELECT $1 FROM missing_table", vec![], "42P01"),
        ("SELECT $0", vec![Type::Int4], "42P02"),
        ("SELECT $1", vec![], "42P02"),
        ("SELECT $2", vec![Type::Int4], "42P02"),
        ("SELECT $129", vec![Type::Int4; 128], "54000"),
        ("SELECT 1", vec![Type::Int4; 129], "54000"),
        ("SELECT $1", vec![Type::Unknown], "0A000"),
    ] {
        assert_eq!(prepare(query, &catalog, &types).err().unwrap().code, code);
    }
    assert!(parser::parse("SELECT $99999999999999999999999999999999999999").is_err());
    assert_eq!(parser::parse("SELECT $1oops").err().unwrap().code, "42601");
    assert_eq!(
        prepare("SELECT $01", &catalog, &[Type::Int4])
            .unwrap()
            .execute_with_parameters(&[Value::Integer(1)])
            .unwrap()
            .rows,
        vec![vec![Value::Integer(1)]]
    );
    let values = vec![Value::Integer(9); 128];
    assert_eq!(
        prepare("SELECT $128", &catalog, &[Type::Int4; 128])
            .unwrap()
            .execute_with_parameters(&values)
            .unwrap()
            .rows,
        vec![vec![Value::Integer(9)]]
    );
}

#[test]
fn supplied_values_are_validated_even_when_unused_or_limit_zero() {
    let catalog = Catalog::default();
    for (types, values, code) in [
        (vec![Type::Int4], vec![], "08P01"),
        (vec![], vec![Value::Null], "08P01"),
        (vec![Type::Int4], vec![Value::Text("1".into())], "42804"),
        (vec![Type::Text], vec![Value::Integer(1)], "42804"),
        (vec![Type::Bool], vec![Value::Integer(1)], "42804"),
        (
            vec![Type::Int4],
            vec![Value::Integer(i32::MAX as i64 + 1)],
            "22003",
        ),
        (
            vec![Type::Int4],
            vec![Value::Integer(i32::MIN as i64 - 1)],
            "22003",
        ),
        (
            vec![Type::Text],
            vec![Value::Text("bad\0text".into())],
            "22021",
        ),
    ] {
        let plan = prepare("SELECT 1 LIMIT 0", &catalog, &types).unwrap();
        assert_eq!(
            plan.execute_with_parameters(&values).err().unwrap().code,
            code
        );
    }
    let values = vec![Value::Text("x".repeat(900 * 1024)); 40];
    let plan = prepare("SELECT 1 LIMIT 0", &catalog, &[Type::Text; 40]).unwrap();
    assert_eq!(
        plan.execute_with_parameters(&values).err().unwrap().code,
        "54000"
    );
    let plan = prepare("SELECT 1 LIMIT 0", &catalog, &[Type::Text]).unwrap();
    assert_eq!(
        plan.execute_with_parameters(&[Value::Text("x".repeat(1024 * 1024 + 1))])
            .err()
            .unwrap()
            .code,
        "54000"
    );
}

#[test]
fn repeated_parameter_results_remain_under_query_payload_budget() {
    let catalog = Catalog::default();
    let projections = vec!["$1"; 128].join(",");
    for (query, width) in [
        (format!("SELECT {projections}"), 128),
        (format!("SELECT $1 ORDER BY {projections}"), 1),
    ] {
        let plan = prepare(&query, &catalog, &[Type::Text]).unwrap();
        assert_eq!(plan.describe().len(), width);
        assert_eq!(
            plan.execute_with_parameters(&[Value::Text("x".repeat(512 * 1024))])
                .err()
                .unwrap()
                .code,
            "54000"
        );
    }
}

#[test]
fn parameters_flow_through_lazy_and_comparison_expressions() {
    let catalog = Catalog::default();
    let plan = prepare(
        "SELECT CASE WHEN $1 THEN COALESCE($2, $3) ELSE $4::int END AS chosen, NULLIF($2, $3), GREATEST($2, $3), LEAST($2, $3)",
        &catalog,
        &[Type::Bool, Type::Int4, Type::Int4, Type::Text],
    )
    .unwrap();
    assert_eq!(
        plan.execute_with_parameters(&[
            Value::Bool(true),
            Value::Integer(4),
            Value::Integer(9),
            Value::Text("invalid".into())
        ])
        .unwrap()
        .rows,
        vec![vec![
            Value::Integer(4),
            Value::Integer(4),
            Value::Integer(9),
            Value::Integer(4)
        ]]
    );
    let plan = prepare(
        "SELECT CASE WHEN $1 THEN $2 ELSE $3::int END, COALESCE($2, $4), NULLIF($4, $4)",
        &catalog,
        &[Type::Bool, Type::Int4, Type::Text, Type::Int4],
    )
    .unwrap();
    assert_eq!(
        plan.execute_with_parameters(&[
            Value::Bool(false),
            Value::Null,
            Value::Text("5".into()),
            Value::Integer(9),
        ])
        .unwrap()
        .rows,
        vec![vec![Value::Integer(5), Value::Integer(9), Value::Null]]
    );
    let plan = prepare("SELECT $1::int", &catalog, &[Type::Text]).unwrap();
    assert_eq!(plan.describe()[0].ty.oid(), 23);
    assert_eq!(
        plan.execute_with_parameters(&[Value::Text("invalid".into())])
            .err()
            .unwrap()
            .code,
        "22P02"
    );
}

#[test]
fn parameters_reach_join_filter_order_pagination_and_table_functions() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE parameter_rows (n int)", &mut catalog).unwrap();
    run(
        "INSERT INTO parameter_rows VALUES (3), (1), (2)",
        &mut catalog,
    )
    .unwrap();
    let plan = prepare(
        "SELECT a.n FROM parameter_rows AS a JOIN parameter_rows AS b ON a.n = b.n AND a.n > $1 WHERE b.n <> $2 ORDER BY $3, a.n LIMIT $4 OFFSET $5",
        &catalog,
        &[Type::Int4, Type::Int4, Type::Int4, Type::Int8, Type::Int8],
    ).unwrap();
    assert_eq!(
        plan.execute_with_parameters(&[
            Value::Integer(0),
            Value::Integer(2),
            Value::Integer(1),
            Value::Integer(1),
            Value::Integer(1)
        ])
        .unwrap()
        .rows,
        vec![vec![Value::Integer(3)]]
    );
    let plan = prepare(
        "SELECT sql_error_code FROM pg_input_error_info($1, $2)",
        &catalog,
        &[Type::Text, Type::Text],
    )
    .unwrap();
    assert_eq!(
        plan.execute_with_parameters(&[Value::Text("invalid".into()), Value::Text("bool".into())])
            .unwrap()
            .rows,
        vec![vec![Value::Text("22P02".into())]]
    );
}

#[test]
fn distinct_keeps_parameter_identity_separate_from_values_and_literals() {
    let catalog = Catalog::default();
    for query in [
        "SELECT DISTINCT $1 ORDER BY $2",
        "SELECT DISTINCT 1 ORDER BY $1",
    ] {
        assert_eq!(
            prepare(query, &catalog, &[Type::Int4, Type::Int4])
                .err()
                .unwrap()
                .code,
            "42P10"
        );
    }
    let plan = prepare(
        "SELECT DISTINCT $1 AS x, $1 AS x ORDER BY x",
        &catalog,
        &[Type::Int4],
    )
    .unwrap();
    assert_eq!(
        plan.execute_with_parameters(&[Value::Integer(7)])
            .unwrap()
            .rows,
        vec![vec![Value::Integer(7), Value::Integer(7)]]
    );
    assert_eq!(
        prepare(
            "SELECT $1 AS x, $2 AS x ORDER BY x",
            &catalog,
            &[Type::Int4, Type::Int4]
        )
        .err()
        .unwrap()
        .code,
        "42702"
    );
}
