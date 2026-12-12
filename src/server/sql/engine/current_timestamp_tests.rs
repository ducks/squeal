use super::*;
use crate::sql::{PreparedStatement, parser, timezone::TimeZone};

fn context(value: i64, timezone: TimeZone) -> EvaluationContext<'static> {
    EvaluationContext {
        transaction_timestamp: Some(value),
        timezone,
        ..EvaluationContext::default()
    }
}

fn execute(sql: &str, catalog: &mut Catalog, context: EvaluationContext) -> Result<Output> {
    execute_with_context(parser::parse(sql)?, catalog, context)
}

#[test]
fn clock_preparation_preserves_type_precision_and_reuses_execution_epoch() {
    let catalog = Catalog::default();
    let plan = PreparedStatement::prepare_with_context(
        parser::parse("SELECT CURRENT_TIMESTAMP, CURRENT_TIMESTAMP(3), pg_catalog.now()").unwrap(),
        &catalog,
        &[],
        BindingContext::default(),
    )
    .unwrap();
    assert_eq!(
        plan.describe().iter().map(|c| c.ty).collect::<Vec<_>>(),
        vec![
            Type::Timestamptz(None),
            Type::Timestamptz(Some(3)),
            Type::Timestamptz(None)
        ]
    );
    for (epoch, rounded) in [(1_234_567, 1_235_000), (-1_234_567, -1_235_000)] {
        let result = plan
            .execute_select(&catalog, &[], context(epoch, TimeZone::LosAngeles))
            .unwrap();
        assert_eq!(
            result.rows,
            vec![vec![
                Value::Timestamptz(epoch),
                Value::Timestamptz(rounded),
                Value::Timestamptz(epoch)
            ]]
        );
    }
    assert_eq!(
        plan.execute_select(&catalog, &[], EvaluationContext::default())
            .err()
            .unwrap()
            .code,
        "XX000"
    );
}

#[test]
fn defaults_keep_definition_literals_and_runtime_clock_zone_separate_after_serialization() {
    let mut catalog = Catalog::default();
    execute("CREATE TABLE clocks (id int, stamp timestamptz DEFAULT CURRENT_TIMESTAMP(3), local timestamp DEFAULT now(), fixed timestamptz DEFAULT '2000-01-01', runtime timestamptz DEFAULT '2000-01-01'::text::timestamptz)",
        &mut catalog,context(99,TimeZone::LosAngeles)).unwrap();
    catalog = serde_json::from_value(serde_json::to_value(catalog).unwrap()).unwrap();
    catalog.validate().unwrap();
    execute(
        "INSERT INTO clocks (id) VALUES (1)",
        &mut catalog,
        context(1_234_567, TimeZone::LosAngeles),
    )
    .unwrap();
    execute(
        "INSERT INTO clocks (id) VALUES (2)",
        &mut catalog,
        context(2_345_678, TimeZone::Utc),
    )
    .unwrap();
    assert_eq!(
        catalog.tables["clocks"].rows[0],
        vec![
            Value::Integer(1),
            Value::Timestamptz(1_235_000),
            Value::Timestamp(1_234_567 - 28_800_000_000),
            Value::Timestamptz(28_800_000_000),
            Value::Timestamptz(28_800_000_000)
        ]
    );
    assert_eq!(
        catalog.tables["clocks"].rows[1],
        vec![
            Value::Integer(2),
            Value::Timestamptz(2_346_000),
            Value::Timestamp(2_345_678),
            Value::Timestamptz(28_800_000_000),
            Value::Timestamptz(0)
        ]
    );
}

#[test]
fn altered_clock_defaults_round_then_convert_and_invalid_changes_are_atomic() {
    let mut catalog = Catalog::default();
    let ctx = context(1_600_000, TimeZone::Utc);
    execute(
        "CREATE TABLE changed (stamp timestamp DEFAULT CURRENT_TIMESTAMP)",
        &mut catalog,
        ctx,
    )
    .unwrap();
    execute(
        "ALTER TABLE changed ALTER stamp SET DEFAULT CURRENT_TIMESTAMP(0)",
        &mut catalog,
        ctx,
    )
    .unwrap();
    execute("INSERT INTO changed DEFAULT VALUES", &mut catalog, ctx).unwrap();
    assert_eq!(
        catalog.tables["changed"].rows[0],
        vec![Value::Timestamp(2_000_000)]
    );
    let previous = serde_json::to_value(&catalog).unwrap();
    assert!(
        execute(
            "ALTER TABLE changed ALTER stamp SET DEFAULT now(1)",
            &mut catalog,
            ctx
        )
        .is_err()
    );
    assert_eq!(previous, serde_json::to_value(&catalog).unwrap());
    execute(
        "ALTER TABLE changed ALTER stamp DROP DEFAULT",
        &mut catalog,
        ctx,
    )
    .unwrap();
    execute("INSERT INTO changed DEFAULT VALUES", &mut catalog, ctx).unwrap();
    assert_eq!(catalog.tables["changed"].rows[1], vec![Value::Null]);
}

#[test]
fn stored_clock_source_type_precision_and_sequence_identity_are_checked() {
    let mut catalog = Catalog::default();
    execute(
        "CREATE TABLE clocks (stamp timestamptz DEFAULT now())",
        &mut catalog,
        context(0, TimeZone::Utc),
    )
    .unwrap();
    let valid = serde_json::to_value(&catalog).unwrap();
    for (field, value) in [
        ("ty", serde_json::json!("Int8")),
        ("ty", serde_json::json!({"Timestamptz":7})),
        ("value", serde_json::json!({"Timestamptz":0})),
        ("sequence_id", serde_json::json!(1)),
        ("source", serde_json::json!("nextval")),
        ("source", serde_json::json!("unknown_clock")),
    ] {
        let mut corrupt = valid.clone();
        corrupt["tables"]["clocks"]["defaults"]["0"][field] = value;
        assert!(
            serde_json::from_value::<Catalog>(corrupt)
                .map_or(true, |catalog| catalog.validate().is_err()),
            "{field}"
        );
    }
}
