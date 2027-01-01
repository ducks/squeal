use super::engine;
use super::parser::{self, Statement};
use super::types::{Type, Value};
use super::{Database, Session};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

async fn fixture() -> (Session, Session) {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut owner = Session::new(database.clone());
    owner.query("CREATE TABLE cycles (n int)").await.unwrap();
    (owner, Session::new(database))
}

async fn rows(session: &mut Session) -> Vec<Vec<Value>> {
    tokio::time::timeout(
        Duration::from_secs(1),
        session.query("SELECT n FROM cycles ORDER BY n"),
    )
    .await
    .unwrap()
    .unwrap()
    .0
    .rows
}

#[tokio::test]
async fn implicit_cycle_publishes_only_at_sync() {
    let (mut owner, mut observer) = fixture().await;
    owner
        .extended_query("INSERT INTO cycles VALUES (1)")
        .await
        .unwrap();
    owner
        .extended_query("INSERT INTO cycles VALUES (2)")
        .await
        .unwrap();
    assert_eq!(
        owner
            .extended_query("SELECT n FROM cycles ORDER BY n")
            .await
            .unwrap()
            .0
            .rows,
        vec![vec![Value::Integer(1)], vec![Value::Integer(2)]]
    );
    assert!(
        tokio::time::timeout(
            Duration::from_millis(20),
            observer.query("SELECT n FROM cycles")
        )
        .await
        .is_err()
    );
    let outcome = owner.sync().await.unwrap();
    assert_eq!(outcome.status, b'I');
    assert!(outcome.transaction_ended);
    assert_eq!(
        rows(&mut observer).await,
        vec![vec![Value::Integer(1)], vec![Value::Integer(2)]]
    );
    assert!(!owner.sync().await.unwrap().transaction_ended);
}

#[tokio::test]
async fn extended_errors_discard_the_whole_implicit_cycle() {
    for sql in ["SELECT missing", "SELECT 'bad'::text::int"] {
        let (mut owner, mut observer) = fixture().await;
        owner
            .extended_query("INSERT INTO cycles VALUES (1)")
            .await
            .unwrap();
        assert!(owner.extended_query(sql).await.is_err());
        assert!(rows(&mut observer).await.is_empty());
        assert_eq!(owner.sync().await.unwrap().status, b'I');
        owner
            .extended_query("INSERT INTO cycles VALUES (2)")
            .await
            .unwrap();
        owner.sync().await.unwrap();
        assert_eq!(rows(&mut observer).await, vec![vec![Value::Integer(2)]]);
    }
}

#[tokio::test]
async fn explicit_promotion_keeps_earlier_writes_until_commit() {
    let (mut owner, mut observer) = fixture().await;
    owner
        .extended_query("INSERT INTO cycles VALUES (1)")
        .await
        .unwrap();
    assert!(owner.extended_query("BEGIN").await.unwrap().1.is_none());
    let outcome = owner.sync().await.unwrap();
    assert_eq!(outcome.status, b'T');
    assert!(!outcome.transaction_ended);
    owner
        .extended_query("INSERT INTO cycles VALUES (2)")
        .await
        .unwrap();
    owner.sync().await.unwrap();
    assert!(
        tokio::time::timeout(
            Duration::from_millis(20),
            observer.query("SELECT n FROM cycles")
        )
        .await
        .is_err()
    );
    owner.extended_query("COMMIT").await.unwrap();
    assert_eq!(
        rows(&mut observer).await,
        vec![vec![Value::Integer(1)], vec![Value::Integer(2)]]
    );
    owner.sync().await.unwrap();
}

#[tokio::test]
async fn explicit_failure_releases_lock_but_preserves_failed_status() {
    let (mut owner, mut observer) = fixture().await;
    owner.extended_query("BEGIN").await.unwrap();
    owner
        .extended_query("INSERT INTO cycles VALUES (1)")
        .await
        .unwrap();
    assert_eq!(
        owner
            .extended_query("SELECT missing")
            .await
            .err()
            .unwrap()
            .code,
        "42703"
    );
    assert!(rows(&mut observer).await.is_empty());
    assert_eq!(owner.sync().await.unwrap().status, b'E');
    assert_eq!(
        owner.extended_query("SELECT 1").await.err().unwrap().code,
        "25P02"
    );
    owner.sync().await.unwrap();
    assert_eq!(
        owner.extended_query("COMMIT").await.unwrap().0.tag,
        "ROLLBACK"
    );
    assert_eq!(owner.sync().await.unwrap().status, b'I');
}

#[tokio::test]
async fn transaction_controls_finish_before_sync() {
    for control in ["COMMIT", "ROLLBACK"] {
        let (mut owner, mut observer) = fixture().await;
        owner
            .extended_query("INSERT INTO cycles VALUES (1)")
            .await
            .unwrap();
        owner.extended_query(control).await.unwrap();
        let expected = if control == "COMMIT" {
            vec![vec![Value::Integer(1)]]
        } else {
            vec![]
        };
        assert_eq!(rows(&mut observer).await, expected);
        owner
            .extended_query("INSERT INTO cycles VALUES (2)")
            .await
            .unwrap();
        owner.extended_error();
        owner.sync().await.unwrap();
        assert_eq!(rows(&mut observer).await, expected);
    }
}

#[tokio::test]
async fn disconnect_discards_implicit_and_promoted_work() {
    for promote in [false, true] {
        let (mut owner, mut observer) = fixture().await;
        owner
            .extended_query("INSERT INTO cycles VALUES (1)")
            .await
            .unwrap();
        if promote {
            owner.extended_query("BEGIN").await.unwrap();
        }
        drop(owner);
        assert!(rows(&mut observer).await.is_empty());
    }
}

#[tokio::test]
async fn prepared_insert_and_preparation_failure_share_cycle_ownership() {
    let (mut owner, mut observer) = fixture().await;
    let Statement::Insert(name, columns, inputs, _, _, _) =
        parser::parse("INSERT INTO cycles VALUES ($1)").unwrap()
    else {
        panic!("insert");
    };
    let plan = owner
        .prepare_extended(|catalog| {
            engine::prepare_insert(name, columns, inputs, catalog, &[Type::Int4])
        })
        .await
        .unwrap();
    owner
        .execute_prepared_insert(plan, &[Value::Integer(3)])
        .await
        .unwrap();
    let failure = owner
        .prepare_extended(|catalog| {
            let Statement::Select(select) = parser::parse("SELECT missing").unwrap() else {
                panic!("select");
            };
            engine::prepare_select(select, catalog).map(|plan| plan.describe())
        })
        .await;
    assert_eq!(failure.err().unwrap().code, "42703");
    assert!(rows(&mut observer).await.is_empty());
    owner.sync().await.unwrap();
}

#[tokio::test]
async fn decode_failure_before_execution_releases_preparation_ownership() {
    let (mut owner, mut observer) = fixture().await;
    owner.start_extended_command().await.unwrap();
    owner.extended_error();
    assert_eq!(owner.sync().await.unwrap().status, b'I');
    assert!(rows(&mut observer).await.is_empty());
}

#[tokio::test]
async fn prepared_parameter_failure_aborts_prior_writes() {
    let (mut owner, mut observer) = fixture().await;
    owner
        .extended_query("INSERT INTO cycles VALUES (1)")
        .await
        .unwrap();
    let Statement::Insert(name, columns, inputs, _, _, _) =
        parser::parse("INSERT INTO cycles VALUES ($1)").unwrap()
    else {
        panic!("insert");
    };
    let plan = owner
        .prepare_extended(|catalog| {
            engine::prepare_insert(name, columns, inputs, catalog, &[Type::Int4])
        })
        .await
        .unwrap();
    assert_eq!(
        owner
            .execute_prepared_insert(plan, &[Value::Text("wrong type".into())])
            .await
            .err()
            .unwrap()
            .code,
        "42804"
    );
    assert!(rows(&mut observer).await.is_empty());
    assert_eq!(owner.sync().await.unwrap().status, b'I');
}

struct DataDirectory(std::path::PathBuf);

impl DataDirectory {
    fn new() -> Self {
        use std::os::unix::fs::DirBuilderExt;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("squeal-cycle-{}-{nonce}", std::process::id()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .unwrap();
        Self(path)
    }
}

impl Drop for DataDirectory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn durable(path: &std::path::Path, checkpoint_every: u64) -> (Session, Session, std::fs::File) {
    let mut opened =
        crate::storage::open(path, &["postgres".into()], checkpoint_every, true).unwrap();
    let recovered = opened.databases.pop().unwrap();
    let database = Arc::new(Mutex::new(
        Database::durable(recovered.catalog, recovered.store).unwrap(),
    ));
    (
        Session::new(database.clone()),
        Session::new(database),
        opened.lock,
    )
}

#[tokio::test]
async fn synchronized_writes_recover_but_disconnected_cycle_does_not() {
    let directory = DataDirectory::new();
    let path = directory.0.join("live");
    {
        let (mut owner, observer, _lock) = durable(&path, 16);
        owner.query("CREATE TABLE cycles (n int)").await.unwrap();
        owner
            .extended_query("INSERT INTO cycles VALUES (1)")
            .await
            .unwrap();
        owner.sync().await.unwrap();
        owner
            .extended_query("INSERT INTO cycles VALUES (2)")
            .await
            .unwrap();
        drop(owner);
        drop(observer);
    }
    let (mut recovered, _observer, _lock) = durable(&path, 16);
    assert_eq!(rows(&mut recovered).await, vec![vec![Value::Integer(1)]]);
}

#[tokio::test]
async fn sync_storage_failure_poisoning_prevents_successful_retries() {
    let directory = DataDirectory::new();
    let path = directory.0.join("live");
    let (mut owner, mut observer, _lock) = durable(&path, 1);
    owner.query("CREATE TABLE cycles (n int)").await.unwrap();
    owner
        .extended_query("INSERT INTO cycles VALUES (1)")
        .await
        .unwrap();
    // Keep the WAL descriptor valid but make the checkpoint path unavailable.
    // The commit outcome is uncertain, so neither this session nor peers may retry.
    std::fs::rename(&path, directory.0.join("moved")).unwrap();
    assert_eq!(owner.sync().await.err().unwrap().code, "58030");
    assert_eq!(
        owner.extended_query("SELECT 1").await.err().unwrap().code,
        "58030"
    );
    assert_eq!(
        observer.query("SELECT 1").await.err().unwrap().code,
        "58030"
    );
    assert_eq!(owner.query("COMMIT").await.err().unwrap().code, "58030");
}
