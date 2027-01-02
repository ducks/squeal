use super::{Database, Session, Type, Value};
use std::sync::Arc;
use tokio::sync::Mutex;

fn session() -> Session {
    Session::new(Arc::new(Mutex::new(Database::memory())))
}

#[tokio::test]
async fn bound_and_completed_select_snapshots_block_drop_until_released() {
    for completed in [false, true] {
        let mut session = session();
        session.query("CREATE TABLE t (n integer)").await.unwrap();
        session.query("BEGIN").await.unwrap();
        let select = session
            .prepare_statement("SELECT * FROM t", &[])
            .await
            .unwrap();
        let snapshot = session
            .bind_snapshot(&select, 10000)
            .await
            .unwrap()
            .unwrap();
        if completed {
            session
                .execute_bound(&select, &[], Some(&snapshot))
                .await
                .unwrap();
        }
        let drop_plan = session
            .prepare_statement("DROP TABLE t", &[])
            .await
            .unwrap();
        let error = if completed {
            session
                .execute_prepared(&drop_plan, &[])
                .await
                .err()
                .unwrap()
        } else {
            session.query("DROP TABLE t").await.err().unwrap()
        };
        assert_eq!(error.code, "55006");
        assert_eq!(session.status(), b'E');
        session.query("ROLLBACK").await.unwrap();
        session.query("DROP TABLE t").await.unwrap();
        drop(snapshot);
    }

    let mut session = session();
    session.query("CREATE TABLE t (n integer)").await.unwrap();
    session.query("BEGIN").await.unwrap();
    let select = session
        .prepare_statement("SELECT * FROM t", &[])
        .await
        .unwrap();
    let snapshot = session
        .bind_snapshot(&select, 10000)
        .await
        .unwrap()
        .unwrap();
    session
        .execute_bound(&select, &[], Some(&snapshot))
        .await
        .unwrap();
    drop(snapshot);
    session.query("DROP TABLE t").await.unwrap();
    session.query("COMMIT").await.unwrap();
}

#[tokio::test]
async fn bound_select_snapshot_preserves_bind_rows_without_evaluation() {
    let mut session = session();
    session.query("CREATE TABLE t (n integer)").await.unwrap();
    session.query("INSERT INTO t VALUES (1)").await.unwrap();
    session.query("BEGIN").await.unwrap();
    let select = session
        .prepare_statement("SELECT * FROM t", &[])
        .await
        .unwrap();
    let snapshot = session
        .bind_snapshot(&select, 1024 * 1024)
        .await
        .unwrap()
        .unwrap();
    let insert = session
        .prepare_statement("INSERT INTO t VALUES (2)", &[])
        .await
        .unwrap();
    assert!(session.bind_snapshot(&insert, 0).await.unwrap().is_none());
    session.execute_prepared(&insert, &[]).await.unwrap();
    session.query("INSERT INTO t VALUES (3)").await.unwrap();
    assert_eq!(
        session
            .execute_bound(&select, &[], Some(&snapshot))
            .await
            .unwrap()
            .0
            .rows,
        vec![vec![Value::Integer(1)]]
    );
    assert_eq!(
        session
            .execute_prepared(&select, &[])
            .await
            .unwrap()
            .0
            .rows
            .len(),
        3
    );
    let bad = session
        .prepare_statement("SELECT 'bad'::text::integer FROM t", &[])
        .await
        .unwrap();
    let bad_snapshot = session
        .bind_snapshot(&bad, 1024 * 1024)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        session
            .execute_bound(&bad, &[], Some(&bad_snapshot))
            .await
            .err()
            .unwrap()
            .code,
        "22P02"
    );
    assert_eq!(session.status(), b'E');
}

#[tokio::test]
async fn snapshot_budget_counts_only_referenced_tables_and_checks_before_retention() {
    let mut session = session();
    let baseline = session.prepare_statement("SELECT 1", &[]).await.unwrap();
    let empty_budget = session
        .bind_snapshot(&baseline, 20000)
        .await
        .unwrap()
        .unwrap()
        .payload_bytes();
    session.sync().await.unwrap();
    session.query("CREATE TABLE t (n text)").await.unwrap();
    let empty_table = session
        .prepare_statement("SELECT * FROM t", &[])
        .await
        .unwrap();
    let table_bytes = session
        .bind_snapshot(&empty_table, 20000)
        .await
        .unwrap()
        .unwrap()
        .payload_bytes();
    session.sync().await.unwrap();
    let text = "x".repeat(10000);
    let expected = table_bytes + size_of::<Vec<Value>>() + size_of::<Value>() + text.len();
    let insert = session
        .prepare_statement("INSERT INTO t VALUES ($1)", &[])
        .await
        .unwrap();
    session
        .execute_prepared(&insert, &[Value::Text(text)])
        .await
        .unwrap();
    session.sync().await.unwrap();
    let constant = session.prepare_statement("SELECT 1", &[]).await.unwrap();
    let constant_snapshot = session
        .bind_snapshot(&constant, empty_budget)
        .await
        .unwrap()
        .unwrap();
    assert!(constant_snapshot.payload_bytes() <= empty_budget);
    let select = session
        .prepare_statement("SELECT * FROM t", &[])
        .await
        .unwrap();
    let snapshot = session
        .bind_snapshot(&select, expected)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.payload_bytes(), expected);
    let aliases = session
        .prepare_statement("SELECT a.n FROM t AS a, t AS b", &[])
        .await
        .unwrap();
    assert_eq!(
        session
            .bind_snapshot(&aliases, snapshot.payload_bytes())
            .await
            .unwrap()
            .unwrap()
            .payload_bytes(),
        snapshot.payload_bytes()
    );
    assert_eq!(
        session
            .bind_snapshot(&select, snapshot.payload_bytes() - 1)
            .await
            .err()
            .unwrap()
            .code,
        "54000"
    );
    assert_eq!(session.status(), b'I');
    session.sync().await.unwrap();
    assert_eq!(
        session.query("SELECT * FROM t").await.unwrap().0.rows.len(),
        1
    );
}

#[tokio::test]
async fn retained_plan_revalidation_checks_schema_without_evaluating_or_writing() {
    let mut session = session();
    session.query("CREATE TABLE t (n integer)").await.unwrap();
    let select = session
        .prepare_statement("SELECT * FROM t", &[])
        .await
        .unwrap();
    let insert = session
        .prepare_statement("INSERT INTO t VALUES ('bad'::text::integer)", &[])
        .await
        .unwrap();
    session.revalidate_statement(&insert).await.unwrap();
    session.sync().await.unwrap();
    session.query("DROP TABLE t").await.unwrap();
    for plan in [&select, &insert] {
        assert_eq!(
            session.revalidate_statement(plan).await.unwrap_err().code,
            "42P01"
        );
        session.sync().await.unwrap();
    }
    session.query("CREATE TABLE t (n text)").await.unwrap();
    for plan in [&select, &insert] {
        assert_eq!(
            session.revalidate_statement(plan).await.unwrap_err().code,
            "0A000"
        );
        session.sync().await.unwrap();
    }
    assert!(
        session
            .query("SELECT * FROM t")
            .await
            .unwrap()
            .0
            .rows
            .is_empty()
    );
}

#[tokio::test]
async fn retained_plans_revalidate_against_fresh_rows_and_utilities_do_not_execute() {
    let mut session = session();
    session.query("CREATE TABLE t (n integer)").await.unwrap();
    let select = session
        .prepare_statement("SELECT * FROM t", &[])
        .await
        .unwrap();
    let insert = session
        .prepare_statement("INSERT INTO t VALUES ($1)", &[])
        .await
        .unwrap();
    let create = session
        .prepare_statement("CREATE TABLE t (n integer)", &[])
        .await
        .unwrap();
    let drop = session
        .prepare_statement("DROP TABLE missing", &[])
        .await
        .unwrap();
    session.sync().await.unwrap();
    session.query("DROP TABLE t").await.unwrap();
    session.query("CREATE TABLE t (n integer)").await.unwrap();
    session.query("INSERT INTO t VALUES (5)").await.unwrap();
    for plan in [&select, &insert, &create, &drop] {
        session.revalidate_statement(plan).await.unwrap();
    }
    assert_eq!(
        session.execute_prepared(&select, &[]).await.unwrap().0.rows,
        vec![vec![Value::Integer(5)]]
    );
    session
        .execute_prepared(&insert, &[Value::Integer(8)])
        .await
        .unwrap();
    assert_eq!(
        session
            .execute_prepared(&select, &[])
            .await
            .unwrap()
            .0
            .rows
            .len(),
        2
    );
    session.sync().await.unwrap();
}

#[tokio::test]
async fn empty_preparation_is_allowed_in_failed_block_but_execution_is_not() {
    let mut session = session();
    session.query("BEGIN").await.unwrap();
    assert!(
        session
            .prepare_statement("SELECT missing", &[])
            .await
            .is_err()
    );
    assert_eq!(session.status(), b'E');
    let empty = session.prepare_statement("", &[]).await.unwrap();
    assert!(empty.parameter_types().is_empty());
    assert!(empty.describe().is_empty());
    assert_eq!(session.status(), b'E');
    assert_eq!(
        session
            .execute_prepared(&empty, &[])
            .await
            .err()
            .unwrap()
            .code,
        "25P02"
    );
    assert_eq!(session.status(), b'E');
    let rollback = session.prepare_statement("ROLLBACK", &[]).await.unwrap();
    session.execute_prepared(&rollback, &[]).await.unwrap();
    assert_eq!(session.status(), b'I');
}

#[tokio::test]
async fn transaction_exit_distinguishes_preparation_from_execution() {
    for command in ["COMMIT", "ROLLBACK"] {
        let mut session = session();
        let select = session.prepare_statement("SELECT 1", &[]).await.unwrap();
        let exit = session.prepare_statement(command, &[]).await.unwrap();
        let (output, notice) = session.execute_prepared(&exit, &[]).await.unwrap();
        assert_eq!(output.tag, command);
        assert_eq!(notice.unwrap().code, "25P01");
        session.sync().await.unwrap();

        session.execute_prepared(&select, &[]).await.unwrap();
        let (_, notice) = session.execute_prepared(&exit, &[]).await.unwrap();
        assert!(notice.is_none());
        session.sync().await.unwrap();

        session.query("BEGIN").await.unwrap();
        let (_, notice) = session.execute_prepared(&exit, &[]).await.unwrap();
        assert!(notice.is_none());
    }
}

#[tokio::test]
async fn prepare_describes_without_execution_and_select_replays_inference() {
    let mut session = session();
    let plan = session
        .prepare_statement("SELECT $1::integer, $1", &[])
        .await
        .unwrap();
    assert_eq!(plan.parameter_types(), &[Type::Int4]);
    assert_eq!(plan.describe().len(), 2);
    let (out, _) = session
        .execute_prepared(&plan, &[Value::Integer(7)])
        .await
        .unwrap();
    assert_eq!(out.rows, vec![vec![Value::Integer(7), Value::Integer(7)]]);
    session.sync().await.unwrap();
    let error = session
        .prepare_statement("SELECT $1, $1::integer", &[])
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, "42P08");
    session.sync().await.unwrap();
    let runtime = session
        .prepare_statement("SELECT 'bad'::text::integer", &[])
        .await
        .unwrap();
    assert_eq!(runtime.describe()[0].ty, Type::Int4);
    assert_eq!(
        session
            .execute_prepared(&runtime, &[])
            .await
            .err()
            .unwrap()
            .code,
        "22P02"
    );
}

#[tokio::test]
async fn owned_insert_and_schema_validation_observe_execution_catalog() {
    let mut session = session();
    session.query("CREATE TABLE t (n integer)").await.unwrap();
    let insert = session
        .prepare_statement("INSERT INTO t VALUES ($1)", &[])
        .await
        .unwrap();
    assert!(insert.describe().is_empty());
    let select = session
        .prepare_statement("SELECT * FROM t", &[])
        .await
        .unwrap();
    assert!(
        session
            .execute_prepared(&select, &[])
            .await
            .unwrap()
            .0
            .rows
            .is_empty()
    );
    session
        .execute_prepared(&insert.clone(), &[Value::Integer(9)])
        .await
        .unwrap();
    assert_eq!(
        session.execute_prepared(&select, &[]).await.unwrap().0.rows,
        vec![vec![Value::Integer(9)]]
    );
    session.sync().await.unwrap();
    session.query("DROP TABLE t").await.unwrap();
    session.query("CREATE TABLE t (n text)").await.unwrap();
    assert_eq!(
        session
            .execute_prepared(&select, &[])
            .await
            .err()
            .unwrap()
            .code,
        "0A000"
    );
    session.sync().await.unwrap();
    assert_eq!(
        session
            .execute_prepared(&insert, &[Value::Integer(9)])
            .await
            .err()
            .unwrap()
            .code,
        "0A000"
    );
}

#[tokio::test]
async fn prepared_transaction_exit_recovers_failed_explicit_block() {
    let mut session = session();
    session.query("BEGIN").await.unwrap();
    assert!(
        session
            .prepare_statement("SELECT nonexistent", &[])
            .await
            .is_err()
    );
    assert_eq!(session.status(), b'E');
    let rollback = session.prepare_statement("ROLLBACK", &[]).await.unwrap();
    assert_eq!(session.status(), b'E');
    assert!(session.take_transaction_ended());
    let (out, _) = session.execute_prepared(&rollback, &[]).await.unwrap();
    assert_eq!(out.tag, "ROLLBACK");
    assert_eq!(session.status(), b'I');
    assert!(session.take_transaction_ended());
    assert!(!session.take_transaction_ended());
    let create = session
        .prepare_statement("CREATE TABLE t (n integer)", &[])
        .await
        .unwrap();
    assert!(create.describe().is_empty());
    session.sync().await.unwrap();
    assert!(session.query("SELECT * FROM t").await.is_err());
}

#[tokio::test]
async fn bound_snapshot_keeps_the_registered_text_search_configuration() {
    let mut session = session();
    session
        .query("CREATE TEXT SEARCH CONFIGURATION lookup_cfg (COPY = english)")
        .await
        .unwrap();
    session.query("BEGIN").await.unwrap();
    let select = session
        .prepare_statement(
            "SELECT to_tsvector('lookup_cfg','the cats'), to_tsvector('english','the cats')",
            &[],
        )
        .await
        .unwrap();
    let snapshot = session
        .bind_snapshot(&select, 1024 * 1024)
        .await
        .unwrap()
        .unwrap();
    session
        .query("DROP TEXT SEARCH CONFIGURATION lookup_cfg")
        .await
        .unwrap();
    let result = session
        .execute_bound(&select, &[], Some(&snapshot))
        .await
        .unwrap()
        .0;
    assert_eq!(result.rows[0][0], result.rows[0][1]);
}
