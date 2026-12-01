use super::engine::{
    PreparedSelect, prepare_select_with_inferred_parameters, prepare_select_with_parameters,
};
use super::parser::{self, Statement};
use super::types::{SqlError, Type, Value};
use super::{Catalog, run};

fn infer<'a>(
    query: &str,
    catalog: &'a Catalog,
    initial: &[Type],
) -> Result<PreparedSelect<'a>, SqlError> {
    let Statement::Select(select) = parser::parse(query)? else {
        panic!("inference test requires SELECT");
    };
    prepare_select_with_inferred_parameters(select, catalog, initial)
}

#[test]
fn membership_infers_parameters_before_execution() {
    let mut catalog = Catalog::default();
    for (query, expected) in [
        ("SELECT $1 IN (1, 2)", vec![Type::Int4]),
        ("SELECT 1 IN ($1, $2)", vec![Type::Int4, Type::Int4]),
        ("SELECT $1 IN ($2, $3)", vec![Type::Text; 3]),
        ("SELECT $1 IN (NULL, 2::bigint)", vec![Type::Int8]),
        ("SELECT true IN ($1, false)", vec![Type::Bool]),
    ] {
        let plan = infer(query, &catalog, &[]).unwrap();
        assert_eq!(plan.parameter_types(), expected, "{query}");
        assert_eq!(plan.describe()[0].ty, Type::Bool);
    }
    let plan = infer("SELECT $1 IN (1, 2), $1 NOT IN (1, 2)", &catalog, &[]).unwrap();
    assert_eq!(
        plan.execute_with_parameters(&[Value::Integer(2)])
            .unwrap()
            .rows,
        vec![vec![Value::Bool(true), Value::Bool(false)]]
    );
    assert_eq!(
        infer("SELECT $1 IN (1, 2), $1 NOT IN (1, 2)", &catalog, &[])
            .unwrap()
            .execute_with_parameters(&[Value::Null])
            .unwrap()
            .rows,
        vec![vec![Value::Null, Value::Null]]
    );
    run("CREATE TABLE in_inference (n int, b bigint)", &mut catalog).unwrap();
    assert_eq!(
        infer("SELECT $1 IN (n, b) FROM in_inference", &catalog, &[])
            .err()
            .unwrap()
            .code,
        "42P08"
    );
}

#[test]
fn inference_resolves_casts_before_values_exist() {
    let catalog = Catalog::default();
    for initial in [vec![], vec![Type::Unknown; 4]] {
        let plan = infer(
            "SELECT $1::bool AS flag, $2::int AS small, $3::bigint AS big, $4::text AS label",
            &catalog,
            &initial,
        )
        .unwrap();
        assert_eq!(
            plan.parameter_types(),
            &[Type::Bool, Type::Int4, Type::Int8, Type::Text]
        );
        assert_eq!(
            plan.describe()
                .iter()
                .map(|c| c.ty.oid())
                .collect::<Vec<_>>(),
            vec![16, 23, 20, 25]
        );
        assert_eq!(
            plan.execute_with_parameters(&[
                Value::Bool(true),
                Value::Integer(7),
                Value::Integer(i64::MAX),
                Value::Null,
            ])
            .unwrap()
            .rows,
            vec![vec![
                Value::Bool(true),
                Value::Integer(7),
                Value::Integer(i64::MAX),
                Value::Null
            ]]
        );
    }
    let plan = infer("SELECT $1::bigint", &catalog, &[Type::Int4]).unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Int4]);
    assert_eq!(plan.describe()[0].ty.oid(), 20);
}

#[test]
fn bare_output_parameters_resolve_to_text_without_examining_values() {
    let catalog = Catalog::default();
    let plan = infer("SELECT $1 AS value", &catalog, &[]).unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Text]);
    assert_eq!(plan.describe()[0].ty.oid(), 25);
    let input = "7'; DROP TABLE unrelated; --".to_owned();
    assert_eq!(
        plan.execute_with_parameters(&[Value::Text(input.clone())])
            .unwrap()
            .rows,
        vec![vec![Value::Text(input)]]
    );
    let plan = infer("SELECT $1", &catalog, &[]).unwrap();
    assert_eq!(
        plan.execute_with_parameters(&[Value::Null]).unwrap().rows,
        vec![vec![Value::Null]]
    );
    let plan = infer("SELECT $1 LIMIT 0", &catalog, &[]).unwrap();
    assert_eq!(
        plan.execute_with_parameters(&[Value::Integer(7)])
            .err()
            .unwrap()
            .code,
        "42804"
    );
}

#[test]
fn inference_uses_predicate_comparison_and_pagination_context() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE inference_rows (n int, flag bool)",
        &mut catalog,
    )
    .unwrap();
    run(
        "INSERT INTO inference_rows VALUES (1, true), (2, false), (3, true)",
        &mut catalog,
    )
    .unwrap();
    let plan = infer(
        "SELECT n FROM inference_rows WHERE $1 AND n > $2 ORDER BY n LIMIT $3 OFFSET $4",
        &catalog,
        &[],
    )
    .unwrap();
    assert_eq!(
        plan.parameter_types(),
        &[Type::Bool, Type::Int4, Type::Int8, Type::Int8]
    );
    assert_eq!(
        plan.execute_with_parameters(&[
            Value::Bool(true),
            Value::Integer(0),
            Value::Integer(1),
            Value::Integer(1)
        ])
        .unwrap()
        .rows,
        vec![vec![Value::Integer(2)]]
    );
    let plan = infer("SELECT NOT $1, $2 IS TRUE, 1 = $3", &catalog, &[]).unwrap();
    assert_eq!(
        plan.parameter_types(),
        &[Type::Bool, Type::Bool, Type::Int4]
    );
    assert_eq!(
        plan.execute_with_parameters(&[Value::Bool(false), Value::Null, Value::Integer(1)])
            .unwrap()
            .rows,
        vec![vec![
            Value::Bool(true),
            Value::Bool(false),
            Value::Bool(true)
        ]]
    );
}

#[test]
fn inference_uses_common_types_and_function_arguments() {
    let catalog = Catalog::default();
    let plan = infer(
        "SELECT COALESCE($1, 1), CASE WHEN $2 THEN $3 ELSE 9::bigint END, GREATEST($4, 2), NULLIF($5, 3)",
        &catalog,
        &[],
    ).unwrap();
    assert_eq!(
        plan.parameter_types(),
        &[Type::Int4, Type::Bool, Type::Int8, Type::Int4, Type::Int4]
    );
    assert_eq!(
        plan.execute_with_parameters(&[
            Value::Null,
            Value::Bool(true),
            Value::Integer(8),
            Value::Integer(4),
            Value::Integer(3)
        ])
        .unwrap()
        .rows,
        vec![vec![
            Value::Integer(1),
            Value::Integer(8),
            Value::Integer(4),
            Value::Null
        ]]
    );
    let plan = infer(
        "SELECT sql_error_code FROM pg_input_error_info($1, $2)",
        &catalog,
        &[],
    )
    .unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Text, Type::Text]);
    assert_eq!(
        plan.execute_with_parameters(&[Value::Text("invalid".into()), Value::Text("bool".into())])
            .unwrap()
            .rows,
        vec![vec![Value::Text("22P02".into())]]
    );
}

#[test]
fn fixed_parameter_preparation_remains_explicit_and_unchanged() {
    let catalog = Catalog::default();
    for (types, code) in [(vec![], "42P02"), (vec![Type::Unknown], "0A000")] {
        let Statement::Select(select) = parser::parse("SELECT $1::int").unwrap() else {
            unreachable!()
        };
        assert_eq!(
            prepare_select_with_parameters(select, &catalog, &types)
                .err()
                .unwrap()
                .code,
            code
        );
    }
    let plan = infer("SELECT 1", &catalog, &[Type::Int4]).unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Int4]);
    assert_eq!(
        plan.execute_with_parameters(&[Value::Integer(1)])
            .unwrap()
            .rows,
        vec![vec![Value::Integer(1)]]
    );
}

#[test]
fn repeated_parameter_inference_preserves_postgresql_analysis_order() {
    let catalog = Catalog::default();
    for (query, message, detail) in [
        (
            "SELECT $1, $1::int",
            "inconsistent types deduced for parameter $1",
            Some("integer versus text"),
        ),
        (
            "SELECT $1 IS NULL, $1::int",
            "could not determine data type of parameter $1",
            None,
        ),
        (
            "SELECT $1 LIMIT $1",
            "inconsistent types deduced for parameter $1",
            Some("bigint versus text"),
        ),
    ] {
        let error = infer(query, &catalog, &[]).err().unwrap();
        assert_eq!(error.code, "42P08", "{query}");
        assert_eq!(error.message, message, "{query}");
        assert_eq!(error.detail.as_deref(), detail, "{query}");
        assert_eq!(error.position, Some(8), "{query}");
    }
    for (query, ty, values) in [
        (
            "SELECT $1::int, $1",
            Type::Int4,
            vec![Value::Integer(7), Value::Integer(7)],
        ),
        (
            "SELECT $1::int, $1::text",
            Type::Int4,
            vec![Value::Integer(7), Value::Text("7".into())],
        ),
        (
            "SELECT $1::text, $1::int",
            Type::Text,
            vec![Value::Text("7".into()), Value::Integer(7)],
        ),
        (
            "SELECT $1::int, $1 IS NULL",
            Type::Int4,
            vec![Value::Integer(7), Value::Bool(false)],
        ),
    ] {
        let plan = infer(query, &catalog, &[]).unwrap();
        assert_eq!(plan.parameter_types(), &[ty], "{query}");
        let input = if ty == Type::Text {
            Value::Text("7".into())
        } else {
            Value::Integer(7)
        };
        assert_eq!(
            plan.execute_with_parameters(&[input]).unwrap().rows,
            vec![values],
            "{query}"
        );
    }
}

#[test]
fn unresolved_parameters_and_gaps_are_rejected() {
    let catalog = Catalog::default();
    for query in ["SELECT $1 IS NULL", "SELECT $2::int"] {
        let error = infer(query, &catalog, &[]).err().unwrap();
        assert_eq!(error.code, "42P18", "{query}");
        assert_eq!(
            error.message, "could not determine data type of parameter $1",
            "{query}"
        );
        assert_eq!(error.position, None, "{query}");
    }
    let plan = infer("SELECT $2::int", &catalog, &[Type::Text]).unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Text, Type::Int4]);
    assert_eq!(
        plan.execute_with_parameters(&[Value::Null, Value::Integer(8)])
            .unwrap()
            .rows,
        vec![vec![Value::Integer(8)]]
    );
    assert_eq!(
        infer("SELECT $0", &catalog, &[]).err().unwrap().code,
        "42P02"
    );
    assert_eq!(
        infer("SELECT 1", &catalog, &[Type::Unknown; 129])
            .err()
            .unwrap()
            .code,
        "54000"
    );
}

#[test]
fn inferred_parameters_keep_distinct_identity_and_unknown_comparison_rules() {
    let catalog = Catalog::default();
    for (query, position) in [
        ("SELECT DISTINCT $1 LIMIT $1", 26),
        ("SELECT $1 ORDER BY $1 LIMIT $1", 29),
    ] {
        let error = infer(query, &catalog, &[]).err().unwrap();
        assert_eq!(error.code, "42804", "{query}");
        assert_eq!(
            error.message, "argument of LIMIT must be type bigint, not type text",
            "{query}"
        );
        assert_eq!(error.position, Some(position), "{query}");
    }
    let plan = infer("SELECT DISTINCT $1 ORDER BY $1", &catalog, &[]).unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Text]);
    assert_eq!(plan.describe()[0].name, "?column?");
    assert_eq!(plan.describe()[0].ty.oid(), 25);
    assert_eq!(
        plan.execute_with_parameters(&[Value::Text("same".into())])
            .unwrap()
            .rows,
        vec![vec![Value::Text("same".into())]]
    );
    let plan = infer("SELECT $1 = $2", &catalog, &[]).unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Text, Type::Text]);
    assert_eq!(
        plan.execute_with_parameters(&[Value::Text("same".into()), Value::Text("same".into())])
            .unwrap()
            .rows,
        vec![vec![Value::Bool(true)]]
    );
    let plan = infer(
        "SELECT DISTINCT $1::int AS value ORDER BY $1::int",
        &catalog,
        &[],
    )
    .unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Int4]);
    assert_eq!(
        plan.execute_with_parameters(&[Value::Integer(9)])
            .unwrap()
            .rows,
        vec![vec![Value::Integer(9)]]
    );
    assert_eq!(
        infer("SELECT DISTINCT $1::int ORDER BY $2::int", &catalog, &[])
            .err()
            .unwrap()
            .code,
        "42P10"
    );
}
