use super::*;
use crate::sql::clock::MessageTime;
use std::time::{Duration, UNIX_EPOCH};

fn time(seconds: u64) -> MessageTime {
    MessageTime::from_system_time(UNIX_EPOCH + Duration::from_secs(946_684_800 + seconds)).unwrap()
}

fn assert_clocks(session: &Session, statement: u64, transaction: Option<u64>) {
    let context = session.evaluation_context();
    assert_eq!(context.statement_timestamp, Some(time(statement).micros()));
    assert_eq!(
        context.transaction_timestamp,
        transaction.map(|value| time(value).micros())
    );
    let names = crate::sql::regclass::RelationNames::default();
    let copied = context.with_relations(&names);
    assert_eq!(copied.statement_timestamp, context.statement_timestamp);
    assert_eq!(copied.transaction_timestamp, context.transaction_timestamp);
}

#[tokio::test]
async fn explicit_clock_survives_messages_sync_and_failed_block_until_exit() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    session.start_message(time(10));
    session.query("BEGIN").await.unwrap();
    session.start_message(time(20));
    session.query("SELECT 1").await.unwrap();
    session.sync().await.unwrap();
    assert_clocks(&session, 20, Some(10));
    session.start_message(time(30));
    assert!(session.query("SELECT missing").await.is_err());
    assert_eq!(session.status(), b'E');
    assert_clocks(&session, 30, Some(10));
    session.start_message(time(40));
    assert_eq!(session.query("SELECT 1").await.err().unwrap().code, "25P02");
    session.sync().await.unwrap();
    assert_clocks(&session, 40, Some(10));
    session.start_message(time(50));
    session.query("ROLLBACK").await.unwrap();
    assert_clocks(&session, 50, None);
    session.start_message(time(60));
    session.query("BEGIN").await.unwrap();
    assert_clocks(&session, 60, Some(60));
    session.query("COMMIT").await.unwrap();
    assert_clocks(&session, 60, None);
    assert!(
        !serde_json::to_string(&database.lock().await.catalog)
            .unwrap()
            .contains("timestamp")
    );
}

#[tokio::test]
async fn parse_sync_bind_and_prepared_reuse_get_distinct_transaction_epochs() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database);
    session.start_message(time(10));
    let statement = session.prepare_statement("SELECT 1", &[]).await.unwrap();
    assert_clocks(&session, 10, Some(10));
    session.start_message(time(20));
    session.revalidate_statement(&statement).await.unwrap();
    assert_clocks(&session, 20, Some(10));
    session.start_message(time(30));
    session.execute_prepared(&statement, &[]).await.unwrap();
    assert_clocks(&session, 30, Some(10));
    session.sync().await.unwrap();
    assert_clocks(&session, 30, None);
    session.start_message(time(40));
    let snapshot = session
        .bind_snapshot(&statement, 1024 * 1024)
        .await
        .unwrap();
    assert_clocks(&session, 40, Some(40));
    session.start_message(time(50));
    session
        .execute_bound(&statement, &[], snapshot.as_ref())
        .await
        .unwrap();
    assert_clocks(&session, 50, Some(40));
    session.sync().await.unwrap();
    assert_clocks(&session, 50, None);
    session.start_message(time(60));
    // Describe revalidation can start a new transaction before the next Bind.
    session.revalidate_statement(&statement).await.unwrap();
    session.start_message(time(70));
    session
        .bind_snapshot(&statement, 1024 * 1024)
        .await
        .unwrap();
    assert_clocks(&session, 70, Some(60));
    session.sync().await.unwrap();
}

#[tokio::test]
async fn lock_wait_keeps_received_epoch_and_empty_query_does_not_acquire_catalog() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    let held = database.lock().await;
    session.start_message(time(10));
    tokio::time::timeout(Duration::from_secs(1), session.query(""))
        .await
        .unwrap()
        .unwrap();
    assert_clocks(&session, 10, None);
    session.start_message(time(20));
    let mut waiting = Box::pin(session.start_extended_command());
    assert!(
        tokio::time::timeout(Duration::from_millis(10), waiting.as_mut())
            .await
            .is_err()
    );
    drop(held);
    waiting.await.unwrap();
    assert_clocks(&session, 20, Some(20));
    session.start_message(time(30));
    session.query("BEGIN").await.err().unwrap();
    // A simple query during an extended cycle remains explicitly unsupported.
    assert_clocks(&session, 30, None);
}

#[tokio::test]
async fn copy_data_and_finish_keep_start_epoch_and_explicit_owner() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database);
    session.start_message(time(1));
    session
        .query("CREATE TABLE clock_rows (id int)")
        .await
        .unwrap();
    session.start_message(time(10));
    let mut copy = session
        .start_copy("COPY clock_rows FROM STDIN")
        .await
        .unwrap()
        .unwrap();
    copy.push(b"1\n").unwrap();
    assert_clocks(&session, 10, Some(10));
    session.finish_copy(copy).await.unwrap();
    assert_clocks(&session, 10, None);
    session.start_message(time(20));
    session.query("BEGIN").await.unwrap();
    session.start_message(time(30));
    let mut copy = session
        .start_copy("COPY clock_rows FROM STDIN")
        .await
        .unwrap()
        .unwrap();
    copy.push(b"2\n").unwrap();
    session.finish_copy(copy).await.unwrap();
    assert_clocks(&session, 30, Some(20));
    session.query("ROLLBACK").await.unwrap();
    assert_clocks(&session, 30, None);
}

#[tokio::test]
async fn idle_execution_context_is_per_message_and_internal_unset_context_is_explicit() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database);
    assert_eq!(session.command_context().transaction_timestamp, None);
    session.start_message(time(10));
    assert_eq!(
        session.command_context().transaction_timestamp,
        Some(time(10).micros())
    );
    session.query("SELECT 1").await.unwrap();
    assert_clocks(&session, 10, None);
    session.start_message(time(20));
    assert_eq!(
        session.command_context().transaction_timestamp,
        Some(time(20).micros())
    );
    session.query("SELECT 2").await.unwrap();
    assert_clocks(&session, 20, None);
    session.start_extended_command().await.unwrap();
    session.extended_query("BEGIN").await.unwrap();
    assert_clocks(&session, 20, Some(20));
    session.query("ROLLBACK").await.unwrap();
    // Transaction changes alone do not create a new message epoch.
    session.query("BEGIN").await.unwrap();
    assert_clocks(&session, 20, Some(20));
    session.query("ROLLBACK").await.unwrap();
}

#[tokio::test]
async fn wall_clock_adjustments_do_not_change_an_active_transaction_epoch() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database);
    session.start_message(time(20));
    session.query("BEGIN").await.unwrap();
    session.start_message(time(10));
    session.query("SELECT 1").await.unwrap();
    assert_clocks(&session, 10, Some(20));
    session.query("COMMIT").await.unwrap();
    session.start_message(time(15));
    session.query("BEGIN").await.unwrap();
    assert_clocks(&session, 15, Some(15));
    session.query("ROLLBACK").await.unwrap();
}
