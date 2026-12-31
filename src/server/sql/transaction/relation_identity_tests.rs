use super::*;
use crate::sql::relation::RelationName;

fn oid(catalog: &Catalog, name: &str) -> u32 {
    catalog
        .relation_identity(&RelationName::new(Some("public".into()), name.into()))
        .unwrap()
        .oid
}

fn next(catalog: &Catalog) -> u64 {
    serde_json::to_value(catalog).unwrap()["next_relation_oid"]
        .as_u64()
        .unwrap()
}

#[tokio::test]
async fn view_ddl_reserves_identity_only_on_execution_and_rollback_burns_it() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    let original = next(&database.lock().await.catalog);
    let prepared = session
        .prepare_statement("CREATE VIEW prepared_view AS SELECT 1 AS id", &[])
        .await
        .unwrap();
    session.sync().await.unwrap();
    assert_eq!(next(&database.lock().await.catalog), original);
    assert!(!database.lock().await.catalog.has_view("prepared_view"));
    session.execute_prepared(&prepared, &[]).await.unwrap();
    session.sync().await.unwrap();
    let identity = oid(&database.lock().await.catalog, "prepared_view");
    let before = serde_json::to_value(&database.lock().await.catalog).unwrap();
    session.query("BEGIN").await.unwrap();
    session
        .query("CREATE OR REPLACE VIEW prepared_view AS SELECT 2 AS id")
        .await
        .unwrap();
    session.query("ROLLBACK").await.unwrap();
    assert_eq!(
        serde_json::to_value(&database.lock().await.catalog).unwrap(),
        before
    );
    session.query("BEGIN").await.unwrap();
    session.query("DROP VIEW prepared_view").await.unwrap();
    session
        .query("CREATE VIEW prepared_view AS SELECT 3 AS id")
        .await
        .unwrap();
    let provisional = match &session.ownership {
        Ownership::Explicit(tx) => oid(&tx.working, "prepared_view"),
        _ => panic!(),
    };
    assert!(provisional > identity);
    session.query("ROLLBACK").await.unwrap();
    assert_eq!(
        oid(&database.lock().await.catalog, "prepared_view"),
        identity
    );
    session
        .query("CREATE VIEW later_view AS SELECT 4 AS id")
        .await
        .unwrap();
    assert!(oid(&database.lock().await.catalog, "later_view") > provisional);
    database.lock().await.catalog.validate().unwrap();
}

#[tokio::test]
async fn rollback_keeps_reservations_but_restores_original_relations() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    session
        .query("CREATE TABLE entries (id int)")
        .await
        .unwrap();
    let original = oid(&database.lock().await.catalog, "entries");
    session.query("BEGIN").await.unwrap();
    session.query("DROP TABLE entries").await.unwrap();
    session
        .query("CREATE TABLE entries (id int)")
        .await
        .unwrap();
    let replaced = match &session.ownership {
        Ownership::Explicit(tx) => {
            assert_eq!(oid(&tx.committed.catalog, "entries"), original);
            let current = oid(&tx.working, "entries");
            assert!(next(&tx.committed.catalog) > u64::from(current));
            current
        }
        _ => panic!(),
    };
    assert_ne!(original, replaced);
    session.query("ROLLBACK").await.unwrap();
    assert_eq!(oid(&database.lock().await.catalog, "entries"), original);
    session.query("CREATE SEQUENCE later").await.unwrap();
    assert!(oid(&database.lock().await.catalog, "later") > replaced);
    database.lock().await.catalog.validate().unwrap();
}

#[tokio::test]
async fn provisional_drop_commit_and_failed_transaction_preserve_highwater() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    session.query("BEGIN").await.unwrap();
    session.query("CREATE SEQUENCE provisional").await.unwrap();
    let allocated = match &session.ownership {
        Ownership::Explicit(tx) => {
            assert!(
                tx.committed
                    .catalog
                    .relation_identity(&RelationName::new(None, "provisional".into()))
                    .is_err()
            );
            oid(&tx.working, "provisional")
        }
        _ => panic!(),
    };
    session.query("DROP SEQUENCE provisional").await.unwrap();
    session.query("COMMIT").await.unwrap();
    assert_eq!(
        next(&database.lock().await.catalog),
        u64::from(allocated) + 1
    );
    session.query("BEGIN").await.unwrap();
    session
        .query("CREATE TABLE failed_rows (id int)")
        .await
        .unwrap();
    assert!(session.query("SELECT 'bad'::int4").await.is_err());
    session.query("ROLLBACK").await.unwrap();
    session
        .query("CREATE TABLE surviving (id int)")
        .await
        .unwrap();
    assert!(oid(&database.lock().await.catalog, "surviving") > allocated + 1);
    database.lock().await.catalog.validate().unwrap();
}

#[tokio::test]
async fn utility_prepare_does_not_allocate_before_execute() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    let original = next(&database.lock().await.catalog);
    let prepared = session
        .prepare_statement("CREATE TABLE prepared_relation (id int)", &[])
        .await
        .unwrap();
    session.sync().await.unwrap();
    assert_eq!(next(&database.lock().await.catalog), original);
    session.execute_prepared(&prepared, &[]).await.unwrap();
    session.sync().await.unwrap();
    assert_eq!(
        oid(&database.lock().await.catalog, "prepared_relation"),
        original as u32
    );
    assert!(
        session
            .query("CREATE TABLE invalid_relation (id int, id int)")
            .await
            .is_err()
    );
    assert_eq!(next(&database.lock().await.catalog), original + 1);
}

#[tokio::test]
async fn aborted_final_oid_stays_exhausted_without_publishing_relation() {
    let mut database = Database::memory();
    let mut stored = serde_json::to_value(&database.catalog).unwrap();
    stored["next_relation_oid"] = serde_json::json!(u32::MAX);
    database.catalog = serde_json::from_value(stored).unwrap();
    let database = Arc::new(Mutex::new(database));
    let mut session = Session::new(database.clone());
    session.query("BEGIN").await.unwrap();
    session
        .query("CREATE TABLE final_reservation (id int)")
        .await
        .unwrap();
    session.query("ROLLBACK").await.unwrap();
    assert_eq!(
        next(&database.lock().await.catalog),
        u64::from(u32::MAX) + 1
    );
    assert!(
        database
            .lock()
            .await
            .catalog
            .relation_identity(&RelationName::new(None, "final_reservation".into()))
            .is_err()
    );
    assert_eq!(
        session
            .query("CREATE SEQUENCE exhausted")
            .await
            .err()
            .unwrap()
            .code,
        "54000"
    );
    database.lock().await.catalog.validate().unwrap();
}

#[tokio::test]
async fn relation_stats_locks_follow_savepoints_and_transaction_end() {
    use crate::sql::Value;

    async fn check(session: &mut Session, expected: &[&str]) {
        for relation in ["measures", "measures_idx"] {
            let sql = format!(
                "SELECT mode FROM pg_locks WHERE relation = '{relation}'::regclass AND pid = pg_backend_pid() AND granted"
            );
            let rows = Box::pin(session.query(&sql)).await.unwrap().0.rows;
            let modes = if expected.contains(&relation) {
                vec![vec![Value::Text("ShareUpdateExclusiveLock".into())]]
            } else {
                vec![]
            };
            assert_eq!(rows, modes, "{relation}");
        }
    }

    fn register(session: &mut Session, with_index: bool) {
        let Ownership::Explicit(tx) = &mut session.ownership else {
            panic!("expected transaction")
        };
        let table = oid(&tx.working, "measures");
        let index = with_index.then(|| oid(&tx.working, "measures_idx"));
        tx.lock_relations(
            std::iter::once(table).chain(index),
            "ShareUpdateExclusiveLock",
        );
    }

    let mut session = Session::new(Arc::new(Mutex::new(Database::memory())));
    Box::pin(session.query("CREATE TABLE measures(n int)"))
        .await
        .unwrap();
    Box::pin(session.query("CREATE INDEX measures_idx ON measures(n)"))
        .await
        .unwrap();
    Box::pin(session.query("BEGIN")).await.unwrap();
    register(&mut session, false);
    Box::pin(session.query("SAVEPOINT before_index"))
        .await
        .unwrap();
    register(&mut session, true);
    register(&mut session, true);
    check(&mut session, &["measures", "measures_idx"]).await;
    Box::pin(session.query("ROLLBACK TO before_index"))
        .await
        .unwrap();
    check(&mut session, &["measures"]).await;
    Box::pin(session.query("COMMIT")).await.unwrap();
    check(&mut session, &[]).await;
    Box::pin(session.query("BEGIN")).await.unwrap();
    register(&mut session, true);
    check(&mut session, &["measures", "measures_idx"]).await;
    Box::pin(session.query("ROLLBACK")).await.unwrap();
    check(&mut session, &[]).await;
}
