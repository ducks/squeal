use super::*;
use crate::sql::Value;

async fn scalar(session: &mut Session, query: &str) -> Value {
    session.query(query).await.unwrap().0.rows[0][0].clone()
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
