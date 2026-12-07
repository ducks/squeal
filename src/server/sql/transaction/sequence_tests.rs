use super::*;
use crate::sql::Value;

async fn scalar(session: &mut Session, query: &str) -> Value {
    session.query(query).await.unwrap().0.rows[0][0].clone()
}

#[tokio::test]
async fn sequence_defaults_preserve_failed_batch_allocations_and_prepare_without_effects() {
    let mut session = Session::new(Arc::new(Mutex::new(Database::memory())));
    session.query("CREATE SEQUENCE generated").await.unwrap();
    session.query("CREATE TABLE generated_rows (id int DEFAULT pg_catalog.nextval('generated'), payload int NOT NULL)").await.unwrap();
    assert_eq!(
        session
            .query("INSERT INTO generated_rows (payload) VALUES (1),(NULL),(3)")
            .await
            .err()
            .unwrap()
            .code,
        "23502"
    );
    assert_eq!(
        scalar(&mut session, "SELECT currval('generated')").await,
        Value::Integer(2)
    );
    assert!(
        session
            .query("SELECT * FROM generated_rows")
            .await
            .unwrap()
            .0
            .rows
            .is_empty()
    );
    let plan = session
        .prepare_statement(
            "INSERT INTO generated_rows(payload) VALUES($1)",
            &[super::super::Type::Int4],
        )
        .await
        .unwrap();
    session.sync().await.unwrap();
    assert_eq!(
        scalar(&mut session, "SELECT currval('generated')").await,
        Value::Integer(2)
    );
    session
        .execute_prepared(&plan, &[Value::Integer(7)])
        .await
        .unwrap();
    session.sync().await.unwrap();
    assert_eq!(
        session
            .query("SELECT * FROM generated_rows")
            .await
            .unwrap()
            .0
            .rows,
        vec![vec![Value::Integer(3), Value::Integer(7)]]
    );
    assert_eq!(
        session
            .query("DROP SEQUENCE generated")
            .await
            .err()
            .unwrap()
            .code,
        "2BP01"
    );
    session.query("DROP TABLE generated_rows").await.unwrap();
    session.query("DROP SEQUENCE generated").await.unwrap();
}

#[tokio::test]
async fn sequence_defaults_distinguish_immutable_preflight_from_runtime_failure() {
    let mut session = Session::new(Arc::new(Mutex::new(Database::memory())));
    session.query("CREATE SEQUENCE generated").await.unwrap();
    session.query("CREATE TABLE generated_rows (id int DEFAULT nextval('generated'), small int2, stamp timestamp)").await.unwrap();
    assert_eq!(
        session
            .query("INSERT INTO generated_rows (small) VALUES (32768)")
            .await
            .err()
            .unwrap()
            .code,
        "22003"
    );
    assert_eq!(
        session
            .query("SELECT currval('generated')")
            .await
            .err()
            .unwrap()
            .code,
        "55000"
    );
    assert_eq!(
        session
            .query("INSERT INTO generated_rows (stamp) VALUES (''::text::timestamp)")
            .await
            .err()
            .unwrap()
            .code,
        "22007"
    );
    assert_eq!(
        scalar(&mut session, "SELECT currval('generated')").await,
        Value::Integer(1)
    );
    assert_eq!(
        session
            .query("INSERT INTO generated_rows (small) VALUES (COALESCE(NULL,1))")
            .await
            .err()
            .unwrap()
            .code,
        "0A000"
    );
    assert_eq!(
        scalar(&mut session, "SELECT currval('generated')").await,
        Value::Integer(1)
    );
    let plan = session
        .prepare_statement(
            "INSERT INTO generated_rows(small) VALUES($1)",
            &[super::super::Type::Int8],
        )
        .await
        .unwrap();
    assert_eq!(
        session
            .execute_prepared(&plan, &[Value::Integer(2)])
            .await
            .err()
            .unwrap()
            .code,
        "0A000"
    );
    assert_eq!(
        scalar(&mut session, "SELECT currval('generated')").await,
        Value::Integer(1)
    );
    assert_eq!(
        session
            .start_copy("COPY generated_rows (small) FROM STDIN")
            .await
            .err()
            .unwrap()
            .code,
        "0A000"
    );
    assert_eq!(
        scalar(&mut session, "SELECT currval('generated')").await,
        Value::Integer(1)
    );
}

#[tokio::test]
async fn sequence_defaults_follow_single_row_projection_and_multirow_values_order() {
    let mut session = Session::new(Arc::new(Mutex::new(Database::memory())));
    session.query("CREATE SEQUENCE generated").await.unwrap();
    session.query("CREATE TABLE generated_rows (a int DEFAULT nextval('generated'), b int DEFAULT nextval('generated'), c int DEFAULT nextval('generated'))").await.unwrap();
    session
        .query("INSERT INTO generated_rows (b,a) VALUES (DEFAULT,DEFAULT)")
        .await
        .unwrap();
    session
        .query("INSERT INTO generated_rows (b,a) VALUES (DEFAULT,DEFAULT),(DEFAULT,DEFAULT)")
        .await
        .unwrap();
    assert_eq!(
        session
            .query("SELECT * FROM generated_rows ORDER BY c")
            .await
            .unwrap()
            .0
            .rows,
        vec![
            vec![Value::Integer(1), Value::Integer(2), Value::Integer(3)],
            vec![Value::Integer(5), Value::Integer(4), Value::Integer(6)],
            vec![Value::Integer(8), Value::Integer(7), Value::Integer(9)],
        ]
    );
    session
        .query("CREATE TABLE failed_rows (a int DEFAULT nextval('generated'), stamp timestamp)")
        .await
        .unwrap();
    assert_eq!(
        session
            .query("INSERT INTO failed_rows (stamp) VALUES (''::text::timestamp), (NULL)")
            .await
            .err()
            .unwrap()
            .code,
        "22007"
    );
    assert_eq!(
        scalar(&mut session, "SELECT currval('generated')").await,
        Value::Integer(9)
    );
    assert_eq!(
        session
            .query("INSERT INTO failed_rows (stamp) VALUES (''::text::timestamp)")
            .await
            .err()
            .unwrap()
            .code,
        "22007"
    );
    assert_eq!(
        scalar(&mut session, "SELECT currval('generated')").await,
        Value::Integer(10)
    );
}

#[tokio::test]
async fn sequence_values_survive_abort_without_publishing_other_changes() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    session
        .query("CREATE SEQUENCE committed_seq")
        .await
        .unwrap();
    session
        .query("CREATE TABLE rows_test (v int)")
        .await
        .unwrap();
    session.query("BEGIN").await.unwrap();
    session
        .query("INSERT INTO rows_test VALUES (1)")
        .await
        .unwrap();
    session
        .query("CREATE SEQUENCE provisional_seq START 40")
        .await
        .unwrap();
    assert_eq!(
        scalar(&mut session, "SELECT nextval('provisional_seq')").await,
        Value::Integer(40)
    );
    assert_eq!(
        scalar(&mut session, "SELECT nextval('committed_seq')").await,
        Value::Integer(1)
    );
    let Ownership::Explicit(tx) = &session.ownership else {
        panic!()
    };
    assert!(
        tx.committed
            .catalog
            .sequence_id(&super::super::relation::RelationName::new(
                None,
                "provisional_seq".into()
            ))
            .is_err()
    );
    assert!(
        engine::execute(
            parser::parse("SELECT * FROM rows_test").unwrap(),
            &mut tx.committed.catalog.clone()
        )
        .unwrap()
        .rows
        .is_empty()
    );
    session.query("ROLLBACK").await.unwrap();
    assert_eq!(
        scalar(&mut session, "SELECT currval('committed_seq')").await,
        Value::Integer(1)
    );
    assert_eq!(
        scalar(&mut session, "SELECT nextval('committed_seq')").await,
        Value::Integer(2)
    );
    session.query("BEGIN").await.unwrap();
    session
        .query("INSERT INTO rows_test VALUES (2)")
        .await
        .unwrap();
    assert_eq!(
        scalar(&mut session, "SELECT nextval('committed_seq')").await,
        Value::Integer(3)
    );
    session.query("COMMIT").await.unwrap();
    assert_eq!(
        scalar(&mut session, "SELECT nextval('committed_seq')").await,
        Value::Integer(4)
    );
    let mut other = Session::new(database);
    assert_eq!(
        other
            .query("SELECT currval('committed_seq')")
            .await
            .err()
            .unwrap()
            .code,
        "55000"
    );
    assert_eq!(
        scalar(&mut other, "SELECT nextval('committed_seq')").await,
        Value::Integer(5)
    );
}

#[tokio::test]
async fn sequence_session_state_and_prepared_identity_remain_distinct() {
    let mut session = Session::new(Arc::new(Mutex::new(Database::memory())));
    session
        .query("CREATE SEQUENCE \"Mixed.Seq\" MINVALUE -10 MAXVALUE 10")
        .await
        .unwrap();
    assert_eq!(
        scalar(
            &mut session,
            "SELECT pg_catalog.setval('public.\"Mixed.Seq\"', +3)"
        )
        .await,
        Value::Integer(3)
    );
    assert_eq!(
        session.query("SELECT lastval()").await.err().unwrap().code,
        "55000"
    );
    assert_eq!(
        scalar(&mut session, "SELECT currval('\"Mixed.Seq\"')").await,
        Value::Integer(3)
    );
    assert_eq!(
        scalar(&mut session, "SELECT nextval('\"Mixed.Seq\"')").await,
        Value::Integer(4)
    );
    scalar(&mut session, "SELECT setval('\"Mixed.Seq\"', 8, false)").await;
    assert_eq!(
        scalar(&mut session, "SELECT lastval()").await,
        Value::Integer(4)
    );
    assert_eq!(
        scalar(&mut session, "SELECT nextval('\"Mixed.Seq\"')").await,
        Value::Integer(8)
    );
    let prepared = session
        .prepare_statement("SELECT nextval('\"Mixed.Seq\"') AS allocated", &[])
        .await
        .unwrap();
    session.sync().await.unwrap();
    assert_eq!(
        scalar(&mut session, "SELECT currval('\"Mixed.Seq\"')").await,
        Value::Integer(8)
    );
    session.query("DROP SEQUENCE \"Mixed.Seq\"").await.unwrap();
    session
        .query("CREATE SEQUENCE \"Mixed.Seq\" START 50")
        .await
        .unwrap();
    assert_eq!(
        session
            .execute_prepared(&prepared, &[])
            .await
            .err()
            .unwrap()
            .code,
        "0A000"
    );
    assert_eq!(
        scalar(&mut session, "SELECT nextval('\"Mixed.Seq\"')").await,
        Value::Integer(50)
    );
    assert_eq!(
        scalar(&mut session, "SELECT setval('\"Mixed.Seq\"', NULL)").await,
        Value::Null
    );
    assert_eq!(
        scalar(&mut session, "SELECT currval('\"Mixed.Seq\"')").await,
        Value::Integer(50)
    );
}

#[tokio::test]
async fn sequence_cache_limit_and_identity_exhaustion_precede_mutation() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    session.query("CREATE SEQUENCE bounded").await.unwrap();
    session.sequence_currvals = (10000..11024).map(|id| (id, 1)).collect();
    assert_eq!(
        session
            .query("SELECT nextval('bounded')")
            .await
            .err()
            .unwrap()
            .code,
        "54000"
    );
    assert!(
        !database
            .lock()
            .await
            .catalog
            .sequence(1)
            .unwrap()
            .2
            .is_called
    );
    session.sequence_currvals.clear();
    assert_eq!(
        scalar(&mut session, "SELECT nextval('bounded')").await,
        Value::Integer(1)
    );
    let mut encoded = serde_json::to_value(Catalog::default()).unwrap();
    encoded["next_sequence_id"] = serde_json::json!(u64::MAX);
    let exhausted: Catalog = serde_json::from_value(encoded).unwrap();
    exhausted.validate().unwrap();
    database.lock().await.catalog = exhausted;
    assert_eq!(
        session
            .query("CREATE SEQUENCE exhausted")
            .await
            .err()
            .unwrap()
            .code,
        "54000"
    );
    assert_eq!(
        serde_json::to_value(&database.lock().await.catalog).unwrap()["sequence_ids"],
        serde_json::json!({})
    );
}

#[test]
fn sequence_migration_is_explicit_and_new_metadata_is_required() {
    assert_eq!(
        parser::parse_relation_name("s--comment").unwrap().name,
        "s--comment"
    );
    assert_eq!(
        parser::parse_relation_name("s --comment").unwrap_err().code,
        "42602"
    );
    assert_eq!(
        parser::parse_relation_name(" public.\"Mixed.Seq\" ")
            .unwrap()
            .name,
        "Mixed.Seq"
    );
    assert_eq!(
        parser::parse_relation_name("123").unwrap_err().code,
        "0A000"
    );
    let mut legacy: Catalog = serde_json::from_value(serde_json::json!({"tables":{}, "sequences":{"legacy":{"ty":"Int8","start":4,"increment":1,"min":1,"max":9,"cache":1,"cycle":false}}})).unwrap();
    assert!(legacy.migrate_sequences().unwrap());
    assert!(!legacy.migrate_sequences().unwrap());
    assert_eq!(legacy.sequence(1).unwrap().2.last_value, 4);
    assert!(!legacy.sequence(1).unwrap().2.is_called);
    for field in ["next_sequence_id", "sequence_ids", "sequence_values"] {
        let mut encoded = serde_json::to_value(Catalog::default()).unwrap();
        encoded.as_object_mut().unwrap().remove(field);
        assert!(
            serde_json::from_value::<Catalog>(encoded).is_err(),
            "{field}"
        );
    }
}
