use super::engine::{PreparedSelect, prepare_select};
use super::parser::{self, Statement};
use super::types::{SqlError, Value};
use super::{Catalog, run};

fn prepare<'a>(query: &str, catalog: &'a Catalog) -> Result<PreparedSelect<'a>, SqlError> {
    let Statement::Select(select) = parser::parse(query)? else {
        panic!("preparation test requires SELECT");
    };
    prepare_select(select, catalog)
}

#[test]
fn describe_defers_runtime_expressions_and_source_evaluation() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE preparation (n int, bad text)", &mut catalog).unwrap();
    run(
        "INSERT INTO preparation VALUES (1, 'invalid')",
        &mut catalog,
    )
    .unwrap();
    for (query, code, oid) in [
        ("SELECT bad::int AS converted FROM preparation", "22P02", 23),
        ("SELECT n FROM preparation WHERE bad::bool", "22P02", 23),
        (
            "SELECT a.n FROM preparation AS a JOIN preparation AS b ON a.bad::bool",
            "22P02",
            23,
        ),
        (
            "SELECT * FROM pg_input_error_info('value', 'missing_type')",
            "42704",
            25,
        ),
        ("SELECT n FROM preparation LIMIT -1", "2201W", 23),
        ("SELECT n FROM preparation OFFSET -1", "2201X", 23),
        (
            "SELECT n FROM preparation LIMIT 'invalid'::text::bigint",
            "22P02",
            23,
        ),
    ] {
        let plan = prepare(query, &catalog).unwrap();
        let columns = plan.describe();
        assert_eq!(columns[0].ty.oid(), oid, "{query}");
        assert_eq!(plan.describe()[0].name, columns[0].name, "{query}");
        assert_eq!(plan.execute().err().unwrap().code, code, "{query}");
    }
    assert_eq!(
        run("SELECT n FROM preparation", &mut catalog).unwrap().rows,
        vec![vec![Value::Integer(1)]]
    );
}

#[test]
fn preparation_reports_binding_errors_even_without_execution() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE preparation_empty (n int)", &mut catalog).unwrap();
    for (query, code) in [
        ("SELECT missing FROM preparation_empty LIMIT 0", "42703"),
        ("SELECT n FROM absent LIMIT 0", "42P01"),
        ("SELECT n FROM preparation_empty WHERE 1 LIMIT 0", "42804"),
        (
            "SELECT CASE WHEN true THEN 1 ELSE missing END LIMIT 0",
            "42703",
        ),
        (
            "SELECT n FROM preparation_empty ORDER BY 2 LIMIT 0",
            "42P10",
        ),
        (
            "SELECT DISTINCT n FROM preparation_empty ORDER BY n::bigint LIMIT 0",
            "42P10",
        ),
        ("SELECT n FROM preparation_empty LIMIT n", "42P10"),
        ("SELECT 'invalid'::int LIMIT 0", "22P02"),
    ] {
        assert_eq!(
            prepare(query, &catalog).err().unwrap().code,
            code,
            "{query}"
        );
    }
}

#[test]
fn prepared_description_preserves_empty_and_computed_metadata() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE preparation_shapes (n int, flag bool)",
        &mut catalog,
    )
    .unwrap();
    let query = "SELECT DISTINCT CASE WHEN flag THEN n::bigint END AS chosen, 'fixed' AS label FROM preparation_shapes ORDER BY chosen";
    let plan = prepare(query, &catalog).unwrap();
    let metadata: Vec<_> = plan
        .describe()
        .into_iter()
        .map(|c| (c.name, c.ty.oid()))
        .collect();
    assert_eq!(metadata, vec![("chosen".into(), 20), ("label".into(), 25)]);
    let output = plan.execute().unwrap();
    assert!(output.rows.is_empty());
    assert_eq!(output.tag, "SELECT 0");
    assert_eq!(
        output
            .columns
            .into_iter()
            .map(|c| (c.name, c.ty.oid()))
            .collect::<Vec<_>>(),
        metadata
    );

    run(
        "INSERT INTO preparation_shapes VALUES (2, true), (2, true), (1, false)",
        &mut catalog,
    )
    .unwrap();
    let plan = prepare(query, &catalog).unwrap();
    assert_eq!(
        plan.execute().unwrap().rows,
        vec![
            vec![Value::Integer(2), Value::Text("fixed".into())],
            vec![Value::Null, Value::Text("fixed".into())]
        ]
    );
}

#[test]
fn describing_large_join_does_not_execute_or_bypass_execution_limits() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE preparation_bound (n int)", &mut catalog).unwrap();
    let rows = vec!["(1)"; 101].join(",");
    run(
        &format!("INSERT INTO preparation_bound VALUES {rows}"),
        &mut catalog,
    )
    .unwrap();
    let query =
        "SELECT a.n FROM preparation_bound AS a JOIN preparation_bound AS b ON false LIMIT 1";
    let plan = prepare(query, &catalog).unwrap();
    assert_eq!(plan.describe()[0].ty.oid(), 23);
    assert_eq!(plan.execute().err().unwrap().code, "54000");
    let plan = prepare(&query.replace("LIMIT 1", "LIMIT 0"), &catalog).unwrap();
    assert_eq!(plan.describe()[0].ty.oid(), 23);
    assert!(plan.execute().unwrap().rows.is_empty());
}
