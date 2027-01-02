use super::types::Value;
use super::*;

fn values(catalog: &mut Catalog, query: &str) -> Vec<Vec<Value>> {
    run(query, catalog).unwrap().rows
}

#[test]
fn names_clip_utf8_and_reject_invalid_stored_or_bound_values() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE names (label name)", &mut catalog).unwrap();
    let result = run(&format!("SELECT '{}'::name", "é".repeat(32)), &mut catalog).unwrap();
    assert_eq!(result.columns[0].ty, Type::Name);
    assert_eq!(result.rows, vec![vec![Value::Text("é".repeat(31))]]);
    run("INSERT INTO names VALUES ('ok')", &mut catalog).unwrap();
    for invalid in ["x".repeat(64), "bad\0name".into()] {
        assert!(
            super::parameters::validate(&[Type::Name], &[Value::Text(invalid.clone())]).is_err()
        );
        let mut data = serde_json::to_value(&catalog).unwrap();
        data["tables"]["names"]["rows"][0][0]["Text"] = invalid.into();
        assert!(
            serde_json::from_value::<Catalog>(data)
                .unwrap()
                .validate()
                .is_err()
        );
    }
}

#[test]
fn membership_is_bounded_and_binds_all_elements() {
    let mut catalog = Catalog::default();
    for (query, code) in [
        ("SELECT 1 IN (1, missing) LIMIT 0".to_owned(), "42703"),
        ("SELECT 1 IN ()".to_owned(), "42601"),
        ("SELECT 1 IN (1) IN (true)".to_owned(), "42601"),
        ("SELECT 1 IN (SELECT 1,2)".to_owned(), "42601"),
        (
            format!("SELECT 1 IN ({})", vec!["1"; 129].join(",")),
            "54000",
        ),
        (
            format!("SELECT {}1{}", "1 IN (".repeat(65), ")".repeat(65)),
            "54000",
        ),
    ] {
        assert_eq!(
            run(&query, &mut catalog).err().unwrap().code,
            code,
            "{query}"
        );
    }
    let query = format!("SELECT 1 IN ({})", vec!["1"; 128].join(","));
    assert_eq!(values(&mut catalog, &query), vec![vec![Value::Bool(true)]]);
}

#[test]
fn searched_case_decodes_legacy_stored_expression() {
    let expr = parser::Expr {
        kind: parser::ExprKind::Literal(Value::Null, Type::Unknown),
        position: 1,
    };
    let legacy = serde_json::json!({"Case": [[[expr, expr]], expr]});
    let decoded: parser::ExprKind = serde_json::from_value(legacy).unwrap();
    assert!(matches!(decoded, parser::ExprKind::Case(_, _, None)));
}

#[test]
fn searched_case_rejects_excessive_depth_and_binds_unreachable_branches() {
    let mut catalog = Catalog::default();
    let query = format!(
        "SELECT {}1{}",
        "CASE WHEN true THEN ".repeat(65),
        " END".repeat(65)
    );
    assert_eq!(run(&query, &mut catalog).err().unwrap().code, "54000");
    for (query, code) in [
        (
            "SELECT CASE WHEN true THEN 1 ELSE missing END LIMIT 0",
            "42703",
        ),
        ("SELECT CASE WHEN 1 THEN 1 END LIMIT 0", "42804"),
        ("SELECT CASE 1 WHEN 1 THEN 2 WHEN false THEN 3 END", "42883"),
    ] {
        assert_eq!(run(query, &mut catalog).err().unwrap().code, code);
    }
    let output = run("SELECT CASE WHEN false THEN 1::bigint END", &mut catalog).unwrap();
    assert_eq!(output.columns[0].ty.oid(), 20);
    assert_eq!(output.rows, vec![vec![Value::Null]]);
}

#[test]
fn distinct_preserves_limits_and_deduplicates_before_pagination() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE duplicates (n int)", &mut catalog).unwrap();
    run(
        "INSERT INTO duplicates VALUES (1), (1), (2), (NULL), (NULL)",
        &mut catalog,
    )
    .unwrap();
    let result = run(
        "SELECT DISTINCT n FROM duplicates ORDER BY 1 LIMIT 2 OFFSET 1",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        result.rows,
        vec![vec![Value::Integer(2)], vec![Value::Null]]
    );
    assert_eq!(result.tag, "SELECT 2");
    assert_eq!(
        run(
            "SELECT DISTINCT n FROM duplicates ORDER BY n::bigint LIMIT 0",
            &mut catalog
        )
        .err()
        .unwrap()
        .code,
        "42P10"
    );
    assert_eq!(
        run("SELECT DISTINCT ON (n) n FROM duplicates", &mut catalog)
            .unwrap()
            .rows,
        vec![
            vec![Value::Integer(1)],
            vec![Value::Integer(2)],
            vec![Value::Null]
        ]
    );
    run("CREATE TABLE distinct_bound (n int)", &mut catalog).unwrap();
    let rows = vec!["(1)"; 101].join(",");
    run(
        &format!("INSERT INTO distinct_bound VALUES {rows}"),
        &mut catalog,
    )
    .unwrap();
    let query = "SELECT DISTINCT a.n FROM distinct_bound AS a, distinct_bound AS b LIMIT 1";
    assert_eq!(run(query, &mut catalog).err().unwrap().code, "54000");
    assert!(
        run(&query.replace("LIMIT 1", "LIMIT 0"), &mut catalog)
            .unwrap()
            .rows
            .is_empty()
    );

    // A single final distinct row must not bypass the pre-dedup payload budget.
    let large = "x".repeat(400_000);
    let query = format!("SELECT DISTINCT '{large}' FROM distinct_bound LIMIT 1");
    assert_eq!(run(&query, &mut catalog).err().unwrap().code, "54000");
}

#[test]
fn order_output_binding_reports_sqlstates_before_execution() {
    let mut catalog = Catalog::default();
    for (sql, code) in [
        ("SELECT 1 AS x, 2 AS x ORDER BY x LIMIT 0", "42702"),
        ("SELECT 1 ORDER BY 0 LIMIT 0", "42P10"),
        ("SELECT 1 ORDER BY '1' LIMIT 0", "42601"),
    ] {
        let error = run(sql, &mut catalog).err().unwrap();
        assert_eq!(error.code, code);
        assert!(error.position.is_some());
    }
    let expressions = (0..513).map(|_| "1").collect::<Vec<_>>().join(",");
    let error = run(&format!("SELECT {expressions} ORDER BY 513"), &mut catalog)
        .err()
        .unwrap();
    assert_eq!(error.code, "54000");
}

#[test]
fn joins_are_bounded_and_reject_unsupported_forms() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE join_bound (n int)", &mut catalog).unwrap();
    let rows = (0..101)
        .map(|n| format!("({n})"))
        .collect::<Vec<_>>()
        .join(",");
    run(
        &format!("INSERT INTO join_bound VALUES {rows}"),
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        run(
            "SELECT a.n FROM join_bound AS a JOIN join_bound AS b ON false LIMIT 1",
            &mut catalog
        )
        .err()
        .unwrap()
        .code,
        "54000"
    );
    assert!(
        run(
            "SELECT a.n FROM join_bound AS a JOIN join_bound AS b ON false LIMIT 0",
            &mut catalog
        )
        .unwrap()
        .rows
        .is_empty()
    );
    assert_eq!(
        run(
            "SELECT a.n FROM join_bound AS a LEFT JOIN join_bound AS b ON false LIMIT 1",
            &mut catalog
        )
        .err()
        .unwrap()
        .code,
        "54000"
    );
    assert!(
        run(
            "SELECT a.n FROM join_bound AS a LEFT JOIN join_bound AS b ON false LIMIT 0",
            &mut catalog
        )
        .unwrap()
        .rows
        .is_empty()
    );
    for sql in [
        "SELECT * FROM join_bound AS a RIGHT JOIN join_bound AS b ON true",
        "SELECT * FROM join_bound AS a FULL JOIN join_bound AS b ON true",
        "SELECT * FROM join_bound AS a CROSS JOIN join_bound AS b",
        "SELECT * FROM join_bound AS a JOIN join_bound AS b USING ()",
    ] {
        assert!(run(sql, &mut catalog).is_err(), "{sql}");
    }
    let explicit = run(
        "SELECT * FROM join_bound AS a JOIN join_bound AS b USING (n) ORDER BY n",
        &mut catalog,
    )
    .unwrap();
    let natural = run(
        "SELECT * FROM join_bound AS a NATURAL JOIN join_bound AS b ORDER BY n",
        &mut catalog,
    )
    .unwrap();
    let full = run(
        "SELECT * FROM join_bound AS a NATURAL FULL JOIN join_bound AS b ORDER BY n",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(full.columns.len(), 1);
    assert_eq!(full.rows, explicit.rows);
    assert_eq!(explicit.rows.len(), 101);
    assert_eq!(natural.columns.len(), 1);
    assert_eq!(natural.rows, explicit.rows);
    let mut deep = "SELECT * FROM join_bound AS a0".to_string();
    for n in 1..=65 {
        deep.push_str(&format!(" JOIN join_bound AS a{n} ON true"));
    }
    assert_eq!(run(&deep, &mut catalog).err().unwrap().code, "54000");
}

#[test]
fn null_comparison_syntax_and_resource_bounds() {
    let mut catalog = Catalog::default();
    for name in ["NULLIF", "GREATEST", "LEAST"] {
        assert_eq!(
            run(&format!("SELECT {name}()"), &mut catalog)
                .err()
                .unwrap()
                .code,
            "42601"
        );
        let query = format!(
            "SELECT {}1{}",
            format!("{name}(1, ").repeat(65),
            ")".repeat(65)
        );
        assert_eq!(run(&query, &mut catalog).err().unwrap().code, "54000");
        let query = format!("SELECT \"{}\"(1, 2)", name.to_lowercase());
        assert_eq!(run(&query, &mut catalog).err().unwrap().code, "42883");
    }
    for sql in ["SELECT NULLIF(1)", "SELECT NULLIF(1, 2, 3)"] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42601");
    }
}

#[test]
fn coalesce_binding_and_nesting_are_bounded() {
    let mut catalog = Catalog::default();
    for (query, code) in [
        ("SELECT COALESCE(1, true)", "42804"),
        ("SELECT COALESCE(1, missing)", "42703"),
        ("SELECT COALESCE(1, 'bad')", "22P02"),
        ("SELECT COALESCE()", "42601"),
        ("SELECT \"coalesce\"(NULL, 1)", "42883"),
    ] {
        assert_eq!(
            run(query, &mut catalog).err().unwrap().code,
            code,
            "{query}"
        );
    }
    let query = format!("SELECT {}1{}", "COALESCE(NULL, ".repeat(65), ")".repeat(65));
    assert_eq!(run(&query, &mut catalog).err().unwrap().code, "54000");
}

#[test]
fn pagination_preserves_schema_errors_and_resource_limits() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE pages (n int, value text)", &mut catalog).unwrap();
    run(
        "INSERT INTO pages VALUES (2, 'invalid'), (1, '1')",
        &mut catalog,
    )
    .unwrap();
    let output = run(
        "SELECT value::int FROM pages ORDER BY n LIMIT 0",
        &mut catalog,
    )
    .unwrap();
    assert!(output.rows.is_empty());
    assert_eq!(output.columns[0].ty.oid(), 23);
    assert_eq!(output.tag, "SELECT 0");
    let first = run(
        "SELECT n FROM pages ORDER BY n FETCH FIRST 1 ROW ONLY",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(first.rows, vec![vec![Value::Integer(1)]]);
    assert_eq!(first.tag, "SELECT 1");
    for (query, code) in [
        ("SELECT * FROM pages LIMIT -1", "2201W"),
        ("SELECT * FROM pages OFFSET -1", "2201X"),
        ("SELECT * FROM pages LIMIT true", "42804"),
        ("SELECT * FROM pages LIMIT n", "42P10"),
        ("SELECT * FROM pages LIMIT 1 LIMIT 2", "0A000"),
        ("SELECT * FROM pages LIMIT 1 WITH TIES", "0A000"),
        ("SELECT missing FROM pages LIMIT 0", "42703"),
    ] {
        assert_eq!(
            run(query, &mut catalog).err().unwrap().code,
            code,
            "{query}"
        );
    }
    run("CREATE TABLE many (n int)", &mut catalog).unwrap();
    let rows = (0..101)
        .map(|n| format!("({n})"))
        .collect::<Vec<_>>()
        .join(",");
    run(&format!("INSERT INTO many VALUES {rows}"), &mut catalog).unwrap();
    assert_eq!(
        run("SELECT a.n FROM many AS a, many AS b LIMIT 1", &mut catalog)
            .err()
            .unwrap()
            .code,
        "54000"
    );
}

#[test]
fn statements_are_atomic_and_names_are_not_fixture_specific() {
    let mut catalog = Catalog::default();
    run("/* nested /* comment */ works */ CREATE TABLE switches (label text, enabled boolean, rank int)", &mut catalog).unwrap();
    run(
        "INSERT INTO switches VALUES ('first', true, 8), ('second', false, 3)",
        &mut catalog,
    )
    .unwrap();
    let error = run(
        "INSERT INTO switches VALUES ('third', true, 4), ('bad', bool 'perhaps', 5)",
        &mut catalog,
    )
    .err()
    .unwrap();
    assert_eq!(error.code, "22P02");
    assert_eq!(
        values(
            &mut catalog,
            "SELECT label FROM switches WHERE enabled IS NOT UNKNOWN ORDER BY rank DESC"
        ),
        vec![
            vec![Value::Text("first".into())],
            vec![Value::Text("second".into())]
        ]
    );
    assert!(run("CREATE TABLE broken (x int, x text)", &mut catalog).is_err());
    run("CREATE TABLE broken (x int)", &mut catalog).unwrap();
    assert!(run("INSERT INTO broken VALUES (7); SELECT 1", &mut catalog).is_err());
    assert!(values(&mut catalog, "SELECT * FROM broken").is_empty());
    assert!(run("INSERT INTO broken VALUES (7), (2147483648)", &mut catalog).is_err());
    assert!(values(&mut catalog, "SELECT * FROM broken").is_empty());
}

#[test]
fn all_three_valued_truth_table_combinations() {
    let mut catalog = Catalog::default();
    let cases = [("false", Some(false)), ("true", Some(true)), ("null", None)];
    for (a_sql, a) in cases {
        for (b_sql, b) in cases {
            let and = match (a, b) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            };
            let or = match (a, b) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            };
            let expected = [and, or]
                .into_iter()
                .map(|v| v.map(Value::Bool).unwrap_or(Value::Null))
                .collect::<Vec<_>>();
            assert_eq!(
                values(
                    &mut catalog,
                    &format!("SELECT (({a_sql}) AND ({b_sql})), (({a_sql}) OR ({b_sql}))")
                ),
                vec![expected]
            );
        }
    }
    assert_eq!(
        values(
            &mut catalog,
            "SELECT false AND 'bad'::text::bool, true OR 'bad'::text::bool"
        ),
        vec![vec![Value::Bool(false), Value::Bool(true)]]
    );
    assert!(run("SELECT true AND 'bad'::text::bool", &mut catalog).is_err());
}

#[test]
fn casts_functions_and_cross_joins() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE colors (active bool, n int)", &mut catalog).unwrap();
    run(
        "INSERT INTO colors VALUES (true, 2), (false, 1), (null, 3)",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        values(
            &mut catalog,
            "SELECT a.n, b.n FROM colors AS a, colors AS b WHERE a.active <> b.active ORDER BY a.n, b.n"
        ),
        vec![
            vec![Value::Integer(1), Value::Integer(2)],
            vec![Value::Integer(2), Value::Integer(1)]
        ]
    );
    assert!(run("SELECT active FROM colors AS a, colors AS b", &mut catalog).is_err());
    assert!(run("SELECT missing FROM colors WHERE false", &mut catalog).is_err());
    assert_eq!(
        values(
            &mut catalog,
            "SELECT 'oF'::boolean, (false OR true)::text, 17::boolean, pg_input_is_valid('maybe', 'boolean')"
        ),
        vec![vec![
            Value::Bool(false),
            Value::Text("true".into()),
            Value::Bool(true),
            Value::Bool(false)
        ]]
    );
    assert_eq!(
        values(
            &mut catalog,
            "SELECT * FROM pg_input_error_info('yes', 'boolean')"
        ),
        vec![vec![Value::Null; 4]]
    );
    assert_eq!(
        run("SELECT bool 'maybe'", &mut catalog)
            .err()
            .unwrap()
            .position,
        Some(13)
    );
    assert_eq!(
        run("SELECT 'maybe'::text::boolean", &mut catalog)
            .err()
            .unwrap()
            .position,
        None
    );
    run("DROP TABLE colors", &mut catalog).unwrap();
    assert!(run("SELECT * FROM colors", &mut catalog).is_err());
}

#[test]
fn empty_results_keep_typed_schema_and_nulls_sort_last() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE readings (b bool, i bigint)", &mut catalog).unwrap();
    let result = run("SELECT b, i FROM readings", &mut catalog).unwrap();
    assert!(result.rows.is_empty());
    assert_eq!(
        result
            .columns
            .iter()
            .map(|c| c.ty.oid())
            .collect::<Vec<_>>(),
        vec![16, 20]
    );
    run(
        "INSERT INTO readings (i) VALUES (3), (null), (-2)",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        values(&mut catalog, "SELECT i FROM readings ORDER BY i"),
        vec![
            vec![Value::Integer(-2)],
            vec![Value::Integer(3)],
            vec![Value::Null]
        ]
    );
}
