use super::engine::{self, PreparedInsert};
use super::parser::{self, Statement};
use super::types::{SqlError, Type, Value};
use super::{Catalog, run};

fn prepare(query: &str, catalog: &Catalog, types: &[Type]) -> Result<PreparedInsert, SqlError> {
    let Statement::Insert(name, columns, rows, _, _, _) =
        parser::parse_with_enums(query, catalog.enum_types())?
    else {
        panic!("write preparation test requires INSERT");
    };
    engine::prepare_insert(name, columns, rows, catalog, types)
}

fn infer(query: &str, catalog: &Catalog, types: &[Type]) -> Result<PreparedInsert, SqlError> {
    let Statement::Insert(name, columns, rows, _, _, _) =
        parser::parse_with_enums(query, catalog.enum_types())?
    else {
        panic!("write preparation test requires INSERT");
    };
    engine::prepare_insert_with_inferred_parameters(name, columns, rows, catalog, types)
}

fn values(query: &str, catalog: &mut Catalog) -> Vec<Vec<Value>> {
    run(query, catalog).unwrap().rows
}

#[test]
fn prepared_insert_and_copy_reject_changed_nullability() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE required_values (id int)", &mut catalog).unwrap();
    let plan = prepare(
        "INSERT INTO required_values VALUES ($1)",
        &catalog,
        &[Type::Int4],
    )
    .unwrap();
    run("DROP TABLE required_values", &mut catalog).unwrap();
    run(
        "CREATE TABLE required_values (id int NOT NULL)",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        plan.clone()
            .execute_with_parameters(&mut catalog, &[Value::Null])
            .err()
            .unwrap()
            .code,
        "0A000"
    );
    assert_eq!(
        plan.with_copy_rows(vec![vec![None]], &catalog)
            .err()
            .unwrap()
            .code,
        "0A000"
    );
    assert!(values("SELECT * FROM required_values", &mut catalog).is_empty());
}

#[test]
fn preparing_and_describing_insert_does_not_change_rows() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE write_shapes (n int, label text, flag bool)",
        &mut catalog,
    )
    .unwrap();
    let plan = prepare(
        "INSERT INTO write_shapes (label, n) VALUES ($1, $2), ($1, $2)",
        &catalog,
        &[Type::Text, Type::Int4],
    )
    .unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Text, Type::Int4]);
    assert!(plan.describe().is_empty());
    assert!(plan.describe().is_empty());
    assert!(values("SELECT * FROM write_shapes", &mut catalog).is_empty());
    let text = "'; DROP TABLE write_shapes; -- café 東京".to_owned();
    let output = plan
        .execute_with_parameters(
            &mut catalog,
            &[Value::Text(text.clone()), Value::Integer(7)],
        )
        .unwrap();
    assert!(output.columns.is_empty());
    assert!(output.rows.is_empty());
    assert_eq!(output.tag, "INSERT 0 2");
    assert_eq!(
        values("SELECT * FROM write_shapes", &mut catalog),
        vec![
            vec![Value::Integer(7), Value::Text(text.clone()), Value::Null],
            vec![Value::Integer(7), Value::Text(text), Value::Null]
        ]
    );
}

#[test]
fn insert_parameters_infer_from_assignment_without_values() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE write_types (small int, big bigint, label text, flag bool)",
        &mut catalog,
    )
    .unwrap();
    let plan = infer(
        "INSERT INTO write_types VALUES ($1, $2, $3, $4)",
        &catalog,
        &[],
    )
    .unwrap();
    assert_eq!(
        plan.parameter_types(),
        &[Type::Int4, Type::Int8, Type::Text, Type::Bool]
    );
    assert!(plan.describe().is_empty());
    let output = plan
        .execute_with_parameters(
            &mut catalog,
            &[
                Value::Integer(8),
                Value::Integer(i64::MAX),
                Value::Null,
                Value::Bool(true),
            ],
        )
        .unwrap();
    assert_eq!(output.tag, "INSERT 0 1");
    assert_eq!(
        values("SELECT * FROM write_types", &mut catalog),
        vec![vec![
            Value::Integer(8),
            Value::Integer(i64::MAX),
            Value::Null,
            Value::Bool(true)
        ]]
    );
    let plan = prepare(
        "INSERT INTO write_types (small) VALUES ($1)",
        &catalog,
        &[Type::Int8],
    )
    .unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Int8]);
    plan.execute_with_parameters(&mut catalog, &[Value::Integer(9)])
        .unwrap();
    assert_eq!(
        values("SELECT small FROM write_types ORDER BY small", &mut catalog),
        vec![vec![Value::Integer(8)], vec![Value::Integer(9)]]
    );
}

#[test]
fn implicit_insert_targets_allow_trailing_omission() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE write_omitted (n int, label text)",
        &mut catalog,
    )
    .unwrap();
    let plan = infer("INSERT INTO write_omitted VALUES ($1)", &catalog, &[]).unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Int4]);
    plan.execute_with_parameters(&mut catalog, &[Value::Integer(4)])
        .unwrap();
    assert_eq!(
        values("SELECT * FROM write_omitted", &mut catalog),
        vec![vec![Value::Integer(4), Value::Null]]
    );
    for query in [
        "INSERT INTO write_omitted (n, label) VALUES (5)",
        "INSERT INTO write_omitted VALUES (5), (6, 'six')",
    ] {
        assert_eq!(prepare(query, &catalog, &[]).err().unwrap().code, "42601");
    }
    assert_eq!(values("SELECT n FROM write_omitted", &mut catalog).len(), 1);
}

#[test]
fn every_insert_row_binds_before_runtime_evaluation() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE write_bind (n int)", &mut catalog).unwrap();
    let query = "INSERT INTO write_bind VALUES ('invalid'::text::int), (missing)";
    assert_eq!(prepare(query, &catalog, &[]).err().unwrap().code, "42703");
    assert_eq!(run(query, &mut catalog).err().unwrap().code, "42703");
    assert!(values("SELECT * FROM write_bind", &mut catalog).is_empty());
    for query in [
        "INSERT INTO write_bind (n, n) VALUES (1, 2)",
        "INSERT INTO write_bind (absent) VALUES (1)",
        "INSERT INTO write_bind VALUES (1, 2)",
    ] {
        assert!(prepare(query, &catalog, &[]).is_err(), "{query}");
        assert!(values("SELECT * FROM write_bind", &mut catalog).is_empty());
    }
}

#[test]
fn insert_assignment_rules_match_reference_and_keep_declared_types() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE write_assignment (n int, label text, flag bool)",
        &mut catalog,
    )
    .unwrap();
    for (query, declared) in [
        ("INSERT INTO write_assignment (n) VALUES ($1)", Type::Text),
        ("INSERT INTO write_assignment (n) VALUES ($1)", Type::Bool),
        (
            "INSERT INTO write_assignment (flag) VALUES ($1)",
            Type::Int4,
        ),
        (
            "INSERT INTO write_assignment (flag) VALUES ($1)",
            Type::Text,
        ),
    ] {
        assert_eq!(
            prepare(query, &catalog, &[declared]).err().unwrap().code,
            "42804",
            "{query}"
        );
    }
    for (declared, input, expected) in [
        (Type::Int4, Value::Integer(7), "7"),
        (Type::Bool, Value::Bool(true), "true"),
    ] {
        let plan = prepare(
            "INSERT INTO write_assignment (label) VALUES ($1)",
            &catalog,
            &[declared],
        )
        .unwrap();
        assert_eq!(plan.parameter_types(), &[declared]);
        plan.execute_with_parameters(&mut catalog, &[input])
            .unwrap();
        assert_eq!(
            values(
                &format!("SELECT label FROM write_assignment WHERE label = '{expected}'"),
                &mut catalog
            ),
            vec![vec![Value::Text(expected.into())]]
        );
    }
    let error = infer(
        "INSERT INTO write_assignment (n, label) VALUES ($1, $1)",
        &catalog,
        &[],
    )
    .err()
    .unwrap();
    assert_eq!(error.code, "42P08");
    assert_eq!(error.detail.as_deref(), Some("integer versus text"));
    assert_eq!(
        prepare(
            "INSERT INTO write_assignment (n) VALUES ('invalid')",
            &catalog,
            &[]
        )
        .err()
        .unwrap()
        .code,
        "22P02"
    );
}

#[test]
fn runtime_insert_failure_does_not_publish_earlier_staged_rows() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE write_atomic (n int)", &mut catalog).unwrap();
    let plan = prepare(
        "INSERT INTO write_atomic VALUES (1), ('invalid'::text::int)",
        &catalog,
        &[],
    )
    .unwrap();
    assert!(plan.describe().is_empty());
    assert_eq!(
        plan.execute_with_parameters(&mut catalog, &[])
            .err()
            .unwrap()
            .code,
        "22P02"
    );
    assert!(values("SELECT * FROM write_atomic", &mut catalog).is_empty());
    let plan = prepare(
        "INSERT INTO write_atomic VALUES (1), ($1)",
        &catalog,
        &[Type::Int8],
    )
    .unwrap();
    assert_eq!(
        plan.execute_with_parameters(&mut catalog, &[Value::Integer(i32::MAX as i64 + 1)])
            .err()
            .unwrap()
            .code,
        "22003"
    );
    assert!(values("SELECT * FROM write_atomic", &mut catalog).is_empty());
}

#[test]
fn write_preparation_checks_schema_again_at_execution() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE write_schema (n int, label text)",
        &mut catalog,
    )
    .unwrap();
    let changed = prepare(
        "INSERT INTO write_schema (n) VALUES ($1)",
        &catalog,
        &[Type::Int4],
    )
    .unwrap();
    run("DROP TABLE write_schema", &mut catalog).unwrap();
    run(
        "CREATE TABLE write_schema (label text, n int)",
        &mut catalog,
    )
    .unwrap();
    assert!(
        changed
            .execute_with_parameters(&mut catalog, &[Value::Integer(4)])
            .is_err()
    );
    assert!(values("SELECT * FROM write_schema", &mut catalog).is_empty());
    let dropped = prepare(
        "INSERT INTO write_schema (n) VALUES ($1)",
        &catalog,
        &[Type::Int4],
    )
    .unwrap();
    run("DROP TABLE write_schema", &mut catalog).unwrap();
    assert_eq!(
        dropped
            .execute_with_parameters(&mut catalog, &[Value::Integer(4)])
            .err()
            .unwrap()
            .code,
        "42P01"
    );
}

#[test]
fn insert_capacity_uses_current_rows_and_failures_are_atomic() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE write_capacity (n int)", &mut catalog).unwrap();
    let Statement::Insert(name, columns, rows, _, _, _) =
        parser::parse("INSERT INTO write_capacity VALUES (1)").unwrap()
    else {
        unreachable!();
    };
    let oversized = vec![rows[0].clone(); 10001];
    assert_eq!(
        engine::prepare_insert(name, columns, oversized, &catalog, &[])
            .err()
            .unwrap()
            .code,
        "54000"
    );
    let plan = prepare("INSERT INTO write_capacity VALUES (2), (3)", &catalog, &[]).unwrap();
    run(
        "INSERT INTO write_capacity SELECT n FROM generate_series(1,99999) n",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        plan.execute_with_parameters(&mut catalog, &[])
            .err()
            .unwrap()
            .code,
        "54000"
    );
    assert_eq!(
        values("SELECT count(*) FROM write_capacity", &mut catalog),
        vec![vec![Value::Integer(99999)]]
    );
}

#[test]
fn prepared_writes_validate_unused_values_and_staged_payload() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE write_payload (label text)", &mut catalog).unwrap();
    let plan = prepare(
        "INSERT INTO write_payload VALUES ('fixed')",
        &catalog,
        &[Type::Int4],
    )
    .unwrap();
    assert_eq!(
        plan.execute_with_parameters(&mut catalog, &[])
            .err()
            .unwrap()
            .code,
        "08P01"
    );
    let plan = prepare(
        "INSERT INTO write_payload VALUES ('fixed')",
        &catalog,
        &[Type::Int4],
    )
    .unwrap();
    assert_eq!(
        plan.execute_with_parameters(&mut catalog, &[Value::Text("7".into())])
            .err()
            .unwrap()
            .code,
        "42804"
    );
    assert!(values("SELECT * FROM write_payload", &mut catalog).is_empty());
    let rows = vec!["($1)"; 65].join(",");
    let plan = prepare(
        &format!("INSERT INTO write_payload VALUES {rows}"),
        &catalog,
        &[Type::Text],
    )
    .unwrap();
    assert_eq!(
        plan.execute_with_parameters(&mut catalog, &[Value::Text("x".repeat(512 * 1024))])
            .err()
            .unwrap()
            .code,
        "54000"
    );
    assert!(values("SELECT * FROM write_payload", &mut catalog).is_empty());
}

#[test]
fn insertion_observes_catalog_payload_added_after_preparation() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE write_existing_payload (label text)",
        &mut catalog,
    )
    .unwrap();
    run("CREATE TABLE write_new_payload (label text)", &mut catalog).unwrap();
    let pending = prepare(
        "INSERT INTO write_new_payload VALUES ($1), ($1), ($1), ($1)",
        &catalog,
        &[Type::Text],
    )
    .unwrap();
    run(
        "CREATE TABLE write_other_payload (label text)",
        &mut catalog,
    )
    .unwrap();
    run(
        "CREATE TABLE write_third_payload (label text)",
        &mut catalog,
    )
    .unwrap();
    let rows = vec!["($1)"; 31].join(",");
    for table in [
        "write_existing_payload",
        "write_other_payload",
        "write_third_payload",
    ] {
        prepare(
            &format!("INSERT INTO {table} VALUES {rows}"),
            &catalog,
            &[Type::Text],
        )
        .unwrap()
        .execute_with_parameters(&mut catalog, &[Value::Text("x".repeat(1024 * 1024))])
        .unwrap();
    }
    assert_eq!(
        pending
            .execute_with_parameters(&mut catalog, &[Value::Text("y".repeat(1024 * 1024))])
            .err()
            .unwrap()
            .code,
        "54000"
    );
    assert!(values("SELECT * FROM write_new_payload", &mut catalog).is_empty());
    assert_eq!(
        values("SELECT 1 FROM write_existing_payload", &mut catalog).len(),
        31
    );
}

#[test]
fn utility_description_has_no_catalog_or_transaction_side_effects() {
    let mut catalog = Catalog::default();
    let missing_drop =
        engine::prepare_utility(parser::parse("DROP TABLE absent_utility").unwrap()).unwrap();
    assert!(missing_drop.describe().is_empty());
    assert_eq!(
        engine::execute(missing_drop.into_statement(), &mut catalog)
            .err()
            .unwrap()
            .code,
        "42P01"
    );
    assert!(engine::prepare_utility(parser::parse("SELECT 1").unwrap()).is_err());
    let create =
        engine::prepare_utility(parser::parse("CREATE TABLE prepared_utility (n int)").unwrap())
            .unwrap();
    assert!(create.describe().is_empty());
    assert_eq!(
        run("SELECT * FROM prepared_utility", &mut catalog)
            .err()
            .unwrap()
            .code,
        "42P01"
    );
    let output = engine::execute(create.into_statement(), &mut catalog).unwrap();
    assert_eq!(output.tag, "CREATE TABLE");
    let duplicate =
        engine::prepare_utility(parser::parse("CREATE TABLE prepared_utility (n int)").unwrap())
            .unwrap();
    assert!(duplicate.describe().is_empty());
    assert_eq!(
        engine::execute(duplicate.into_statement(), &mut catalog)
            .err()
            .unwrap()
            .code,
        "42P07"
    );
    let drop =
        engine::prepare_utility(parser::parse("DROP TABLE prepared_utility").unwrap()).unwrap();
    assert!(drop.describe().is_empty());
    assert!(run("SELECT * FROM prepared_utility", &mut catalog).is_ok());
    assert_eq!(
        engine::execute(drop.into_statement(), &mut catalog)
            .unwrap()
            .tag,
        "DROP TABLE"
    );
    for query in ["BEGIN", "COMMIT", "ROLLBACK"] {
        let control = engine::prepare_utility(parser::parse(query).unwrap()).unwrap();
        assert!(control.describe().is_empty());
        assert!(matches!(
            control.into_statement(),
            Statement::Begin(..) | Statement::Commit | Statement::Rollback
        ));
    }
}

#[test]
fn prepared_insert_rejects_stale_default_then_reprepares() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE altered (id int DEFAULT 1)", &mut catalog).unwrap();
    let plan = prepare("INSERT INTO altered DEFAULT VALUES", &catalog, &[]).unwrap();
    run("ALTER TABLE altered ALTER id SET DEFAULT 2", &mut catalog).unwrap();
    assert_eq!(
        plan.execute_with_parameters(&mut catalog, &[])
            .err()
            .unwrap()
            .code,
        "0A000"
    );
    let plan = prepare("INSERT INTO altered DEFAULT VALUES", &catalog, &[]).unwrap();
    plan.execute_with_parameters(&mut catalog, &[]).unwrap();
    assert_eq!(
        values("SELECT * FROM altered", &mut catalog),
        vec![vec![Value::Integer(2)]]
    );
}

#[test]
fn halfvec_assignments_check_dimensions_and_default_bit_identity() {
    let mut catalog = Catalog::default();
    run("CREATE EXTENSION vector", &mut catalog).unwrap();
    run(
        "CREATE TABLE half_defaults (value halfvec(1) DEFAULT '[0]')",
        &mut catalog,
    )
    .unwrap();
    let stale = prepare("INSERT INTO half_defaults DEFAULT VALUES", &catalog, &[]).unwrap();
    run(
        "ALTER TABLE half_defaults ALTER value SET DEFAULT '[-0]'",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        stale
            .execute_with_parameters(&mut catalog, &[])
            .err()
            .unwrap()
            .code,
        "0A000"
    );
    let fresh = prepare("INSERT INTO half_defaults DEFAULT VALUES", &catalog, &[]).unwrap();
    fresh.execute_with_parameters(&mut catalog, &[]).unwrap();
    assert_eq!(
        values("SELECT value::text FROM half_defaults", &mut catalog),
        vec![vec![Value::Text("[-0]".into())]]
    );

    run(
        "INSERT INTO half_defaults VALUES ('[1]'::halfvec)",
        &mut catalog,
    )
    .unwrap();
    let typed = prepare(
        "INSERT INTO half_defaults VALUES ($1)",
        &catalog,
        &[Type::Halfvec(super::halfvec_type::HalfvecType {
            oid: catalog
                .enum_types()
                .vector
                .installation()
                .unwrap()
                .halfvec_oid,
            dimensions: None,
        })],
    )
    .unwrap();
    typed
        .clone()
        .execute_with_parameters(
            &mut catalog,
            &[Value::Halfvec(super::halfvec::input("[2]").unwrap())],
        )
        .unwrap();
    assert_eq!(
        typed
            .execute_with_parameters(
                &mut catalog,
                &[Value::Halfvec(super::halfvec::input("[2,3]").unwrap())]
            )
            .err()
            .unwrap()
            .code,
        "22000"
    );
    assert_eq!(
        values(
            "SELECT value::text FROM half_defaults ORDER BY value",
            &mut catalog
        ),
        vec![
            vec![Value::Text("[-0]".into())],
            vec![Value::Text("[1]".into())],
            vec![Value::Text("[2]".into())]
        ]
    );

    run("CREATE TABLE half_unbounded (value halfvec)", &mut catalog).unwrap();
    run(
        "INSERT INTO half_unbounded VALUES ('[3]'::halfvec(1))",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        values("SELECT value::text FROM half_unbounded", &mut catalog),
        vec![vec![Value::Text("[3]".into())]]
    );
}

#[test]
fn alter_default_preparation_is_nonexecuting() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE altered_utility (id int DEFAULT 1)",
        &mut catalog,
    )
    .unwrap();
    let plan = engine::prepare_utility(
        parser::parse("ALTER TABLE altered_utility ALTER id SET DEFAULT 2").unwrap(),
    )
    .unwrap();
    assert!(plan.describe().is_empty());
    run("INSERT INTO altered_utility DEFAULT VALUES", &mut catalog).unwrap();
    engine::execute(plan.into_statement(), &mut catalog).unwrap();
    run("INSERT INTO altered_utility DEFAULT VALUES", &mut catalog).unwrap();
    assert_eq!(
        values("SELECT * FROM altered_utility ORDER BY id", &mut catalog),
        vec![vec![Value::Integer(1)], vec![Value::Integer(2)]]
    );
}

#[test]
fn unsupported_alter_forms_leave_metadata_unchanged() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE bounded_alter (id int DEFAULT 1)",
        &mut catalog,
    )
    .unwrap();
    let original = serde_json::to_value(&catalog).unwrap();
    for sql in [
        "ALTER TABLE bounded_alter ALTER id SET DEFAULT 2, ALTER id DROP DEFAULT",
        "ALTER TABLE bounded_alter ALTER id TYPE bigint",
        "ALTER TABLE bounded_alter ADD COLUMN extra int DEFAULT 0",
        "ALTER TABLE bounded_alter ALTER id SET DEFAULT id",
        "ALTER TABLE bounded_alter ALTER id SET DEFAULT $1",
        "ALTER TABLE bounded_alter ALTER id SET DEFAULT DEFAULT",
    ] {
        assert!(run(sql, &mut catalog).is_err(), "{sql}");
        assert_eq!(serde_json::to_value(&catalog).unwrap(), original, "{sql}");
    }
}

#[test]
fn add_column_keeps_existing_default() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE altered (id int DEFAULT 1)", &mut catalog).unwrap();
    run("ALTER TABLE altered ADD COLUMN extra int", &mut catalog).unwrap();
    run("INSERT INTO altered (extra) VALUES (4)", &mut catalog).unwrap();
    assert_eq!(
        run("SELECT * FROM altered", &mut catalog).unwrap().rows,
        vec![vec![Value::Integer(1), Value::Integer(4)]]
    );
    run("ALTER TABLE altered ADD COLUMN another int", &mut catalog).unwrap();
    run(
        "INSERT INTO altered (extra, another) VALUES (5, 6)",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        run("SELECT * FROM altered ORDER BY extra", &mut catalog)
            .unwrap()
            .rows,
        vec![
            vec![Value::Integer(1), Value::Integer(4), Value::Null],
            vec![Value::Integer(1), Value::Integer(5), Value::Integer(6)],
        ]
    );
    let original = serde_json::to_value(&catalog).unwrap();
    assert!(run("ALTER TABLE altered ADD COLUMN another int", &mut catalog).is_err());
    assert_eq!(serde_json::to_value(&catalog).unwrap(), original);
}
