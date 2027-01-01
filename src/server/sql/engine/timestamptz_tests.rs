use super::*;
use crate::sql::{PreparedStatement, parser, timezone::TimeZone};

fn context(timezone: TimeZone) -> EvaluationContext<'static> {
    EvaluationContext {
        timezone,
        ..EvaluationContext::default()
    }
}

#[test]
fn prepared_literals_keep_parse_zone_and_runtime_casts_use_execution_zone() {
    let catalog = Catalog::default();
    let sql = "SELECT '2000-01-01 00:00:00'::timestamptz, '2000-01-01 00:00:00'::text::timestamptz";
    let plan = PreparedStatement::prepare_with_context(
        parser::parse(sql).unwrap(),
        &catalog,
        &[],
        context(TimeZone::LosAngeles).into(),
    )
    .unwrap();
    for (zone, runtime) in [(TimeZone::Utc, 0), (TimeZone::LosAngeles, 28_800_000_000)] {
        let result = plan.execute_select(&catalog, &[], context(zone)).unwrap();
        assert_eq!(
            result.rows,
            vec![vec![
                Value::Timestamptz(28_800_000_000),
                Value::Timestamptz(runtime)
            ]]
        );
    }
    let query =
        parser::parse("SELECT NULLIF('2000-01-01'::timestamp, '2000-01-02'::timestamptz)").unwrap();
    let plan = PreparedStatement::prepare_with_context(
        query,
        &catalog,
        &[],
        context(TimeZone::Utc).into(),
    )
    .unwrap();
    assert_eq!(plan.describe()[0].ty, Type::Timestamp(None));
    assert_eq!(
        plan.execute_select(&catalog, &[], context(TimeZone::Utc))
            .unwrap()
            .rows,
        vec![vec![Value::Timestamp(0)]]
    );
}

#[test]
fn nullif_null_operand_skips_cross_timezone_comparison_conversion() {
    let catalog = Catalog::default();
    let query =
        parser::parse("SELECT NULLIF('30000-01-01'::timestamp, NULL::timestamptz)").unwrap();
    let plan = PreparedStatement::prepare_with_context(
        query,
        &catalog,
        &[],
        context(TimeZone::LosAngeles).into(),
    )
    .unwrap();
    assert_eq!(plan.describe()[0].ty, Type::Timestamp(None));
    assert_eq!(
        plan.execute_select(&catalog, &[], context(TimeZone::LosAngeles))
            .unwrap()
            .rows,
        vec![vec![Value::Timestamp(
            crate::sql::timestamp::input("30000-01-01").unwrap()
        )]]
    );
}

#[test]
fn mixed_comparisons_are_strict_and_in_uses_execution_timezone() {
    let catalog = Catalog::default();
    let sql = "SELECT '30000-01-01'::timestamp = NULL::timestamptz, '30000-01-01'::date IN (NULL::timestamptz), '30000-01-01'::timestamp IN (NULL::timestamptz, NULL::timestamptz), '2000-01-01'::timestamp IN ('2000-01-01 08:00:00+00'::timestamptz, '2000-01-02 00:00:00+00'::timestamptz), '2000-01-01'::date IN ('2000-01-01 08:00:00+00'::timestamptz)";
    let plan = PreparedStatement::prepare_with_context(
        parser::parse(sql).unwrap(),
        &catalog,
        &[],
        context(TimeZone::Utc).into(),
    )
    .unwrap();
    for (zone, matched) in [(TimeZone::Utc, false), (TimeZone::LosAngeles, true)] {
        assert_eq!(
            plan.execute_select(&catalog, &[], context(zone))
                .unwrap()
                .rows,
            vec![vec![
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Bool(matched),
                Value::Bool(matched)
            ]]
        );
    }
}

#[test]
fn unknown_in_left_literal_is_converted_per_group_at_parse() {
    let catalog = Catalog::default();
    let sql = "SELECT '2000-01-01' IN ('2000-01-01 08:00:00+00'::timestamptz, '2000-01-02 00:00:00+00'::timestamptz), '2000-01-01' IN ('2000-01-01 08:00:00+00'::timestamptz, 'different'::text)";
    let plan = PreparedStatement::prepare_with_context(
        parser::parse(sql).unwrap(),
        &catalog,
        &[],
        context(TimeZone::LosAngeles).into(),
    )
    .unwrap();
    assert_eq!(
        plan.execute_select(&catalog, &[], context(TimeZone::Utc))
            .unwrap()
            .rows,
        vec![vec![Value::Bool(true), Value::Bool(true)]]
    );
}

#[tokio::test]
async fn stable_timezone_cast_failure_does_not_precede_sequence_default_effect() {
    let database = std::sync::Arc::new(tokio::sync::Mutex::new(crate::sql::Database::memory()));
    let mut session = crate::sql::Session::new(database);
    session
        .query("CREATE SEQUENCE effect_ids START 10")
        .await
        .unwrap();
    session
        .query("CREATE TABLE effect_rows (id bigint DEFAULT nextval('effect_ids'), at timestamptz)")
        .await
        .unwrap();
    assert!(
        session
            .query("INSERT INTO effect_rows (at) VALUES ('invalid'::text::timestamptz)")
            .await
            .is_err()
    );
    assert_eq!(
        session
            .query("SELECT currval('effect_ids')")
            .await
            .unwrap()
            .0
            .rows,
        vec![vec![Value::Integer(10)]]
    );
    assert!(
        session
            .query("SELECT * FROM effect_rows")
            .await
            .unwrap()
            .0
            .rows
            .is_empty()
    );
}

#[test]
fn insertion_copy_recovery_and_default_bounds_preserve_timestamptz_identity() {
    let mut catalog = Catalog::default();
    crate::sql::run("CREATE TABLE instants (at timestamptz)", &mut catalog).unwrap();
    let query = parser::parse("INSERT INTO instants VALUES ('2000-01-01')").unwrap();
    let Statement::Insert(name, columns, inputs, _, _, _) = query else {
        panic!()
    };
    let plan = prepare_insert_with_context(
        name,
        columns,
        inputs,
        &catalog,
        &[],
        context(TimeZone::LosAngeles).into(),
    )
    .unwrap();
    plan.execute_with_context(&mut catalog, &[], context(TimeZone::Utc))
        .unwrap();
    assert_eq!(
        catalog.tables["instants"].rows.to_vec(),
        vec![vec![Value::Timestamptz(28_800_000_000)]]
    );
    let plan = prepare_insert_with_context(
        RelationName::new(None, "instants".into()),
        None,
        vec![],
        &catalog,
        &[],
        context(TimeZone::Utc).into(),
    )
    .unwrap();
    plan.with_copy_rows_with_context(
        vec![vec![Some("2000-01-01".into())]],
        &catalog,
        context(TimeZone::LosAngeles),
    )
    .unwrap()
    .execute_with_context(&mut catalog, &[], context(TimeZone::Utc))
    .unwrap();
    assert_eq!(
        catalog.tables["instants"].rows[0],
        catalog.tables["instants"].rows[1]
    );
    catalog.validate().unwrap();
    let mut json = serde_json::to_value(&catalog).unwrap();
    json["tables"]["instants"]["rows"][0][0] = serde_json::json!({"Timestamp": 28_800_000_000_i64});
    assert!(
        serde_json::from_value::<Catalog>(json)
            .unwrap()
            .validate()
            .is_err()
    );
    for (sql, expected) in [
        (
            "CREATE TABLE supported (at timestamptz DEFAULT NULL)",
            Value::Null,
        ),
        (
            "CREATE TABLE supported (at text DEFAULT '2000-01-01'::timestamptz::text)",
            Value::Text("2000-01-01 00:00:00+00".into()),
        ),
    ] {
        crate::sql::run(sql, &mut catalog).unwrap();
        crate::sql::run("INSERT INTO supported DEFAULT VALUES", &mut catalog).unwrap();
        assert_eq!(catalog.tables["supported"].rows[0], vec![expected]);
        crate::sql::run("DROP TABLE supported", &mut catalog).unwrap();
    }
}
