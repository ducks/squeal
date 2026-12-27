use super::*;

#[tokio::test(start_paused = true)]
async fn disabled_wait_outlives_old_guard_and_completes_after_release() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    session.query("SET lock_timeout = 0").await.unwrap();
    let held = database.lock().await;
    let mut waiting = Box::pin(session.start_extended_command());
    tokio::select! {
        result = &mut waiting => panic!("acquired a held lock: {}", result.is_ok()),
        _ = tokio::time::sleep(Duration::from_secs(31)) => {}
    }
    drop(held);
    waiting.await.unwrap();
    session.sync().await.unwrap();
    assert_eq!(session.status(), b'I');
    session.query("SELECT 1").await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn timeout_cancels_acquisition_without_rows_and_session_recovers() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    session
        .query("CREATE TABLE locked_rows (id int)")
        .await
        .unwrap();
    session.query("SET lock_timeout = 25").await.unwrap();
    let held = database.lock().await;
    let started = tokio::time::Instant::now();
    let error = session
        .query("INSERT INTO locked_rows VALUES (1)")
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, "55P03");
    assert_eq!(error.message, "canceling statement due to lock timeout");
    assert!(started.elapsed() >= Duration::from_millis(25));
    assert_eq!(session.status(), b'I');
    drop(held);
    assert!(
        session
            .query("SELECT * FROM locked_rows")
            .await
            .unwrap()
            .0
            .rows
            .is_empty()
    );
    session
        .query("INSERT INTO locked_rows VALUES (2)")
        .await
        .unwrap();
    assert_eq!(
        session
            .query("SELECT * FROM locked_rows")
            .await
            .unwrap()
            .0
            .rows
            .len(),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn settings_restore_and_dropped_waiter_do_not_leak_lock_ownership() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    session.query("SET lock_timeout = 40").await.unwrap();
    session.query("BEGIN").await.unwrap();
    session.query("SET LOCAL lock_timeout = 5").await.unwrap();
    assert_eq!(session.settings.lock_timeout_millis(), 5);
    session.query("COMMIT").await.unwrap();
    assert_eq!(session.settings.lock_timeout_millis(), 40);
    session.query("BEGIN").await.unwrap();
    session.query("SET lock_timeout = 10").await.unwrap();
    session.query("ROLLBACK").await.unwrap();
    assert_eq!(session.settings.lock_timeout_millis(), 40);
    let held = database.lock().await;
    let mut waiting = Box::pin(session.start_extended_command());
    tokio::select! {
        result = &mut waiting => panic!("acquired a held lock: {}", result.is_ok()),
        _ = tokio::time::sleep(Duration::from_millis(1)) => {}
    }
    drop(waiting);
    drop(held);
    session.query("SELECT 1").await.unwrap();
    session.query("RESET lock_timeout").await.unwrap();
    assert_eq!(session.settings.lock_timeout_millis(), 0);
}

#[tokio::test(start_paused = true)]
async fn statement_deadline_includes_time_before_waiting_for_the_database() {
    let database = Arc::new(Mutex::new(Database::memory()));
    let mut session = Session::new(database.clone());
    session.query("SET statement_timeout = 25").await.unwrap();
    session.query("SET lock_timeout = 20").await.unwrap();
    let held = database.lock().await;
    session.start_message(super::super::clock::MessageTime::now().unwrap());
    let context = session.evaluation_context();
    tokio::time::advance(Duration::from_millis(15)).await;
    context.check_timeout().unwrap();
    let start = tokio::time::Instant::now();
    let error = session.query("SELECT 1").await.err().unwrap();
    assert_eq!(error.code, "57014");
    assert_eq!(start.elapsed(), Duration::from_millis(10));
    assert_eq!(context.check_timeout().unwrap_err().code, "57014");
    drop(held);
    session.query("SELECT 1").await.unwrap();
}
