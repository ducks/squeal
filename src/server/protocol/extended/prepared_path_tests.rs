use super::*;
use tokio::sync::Mutex;

async fn parse(state: &mut State, session: &mut sql::Session, name: &str, query: &str) {
    let mut data = name.as_bytes().to_vec();
    data.push(0);
    data.extend_from_slice(query.as_bytes());
    data.extend_from_slice(&[0, 0, 0]);
    state.handle(b'P', &data, session).await.unwrap();
}

async fn bind(state: &mut State, session: &mut sql::Session, name: &str, portal: &str) {
    let mut data = portal.as_bytes().to_vec();
    data.push(0);
    data.extend_from_slice(name.as_bytes());
    data.extend_from_slice(&[0; 7]);
    state.handle(b'B', &data, session).await.unwrap();
}

#[tokio::test]
async fn refresh_keeps_portal_plan_and_charges_each_retained_generation() {
    let mut session = sql::Session::new(Arc::new(Mutex::new(sql::Database::memory())));
    let mut state = State::default();
    session
        .query("CREATE TABLE public.kept (id integer)")
        .await
        .unwrap();
    session
        .query("INSERT INTO public.kept VALUES (8)")
        .await
        .unwrap();
    session.query("BEGIN").await.unwrap();
    parse(
        &mut state,
        &mut session,
        "read",
        "SELECT id FROM public.kept",
    )
    .await;
    bind(&mut state, &mut session, "read", "held").await;
    let original = state.statements["read"].clone();
    assert_eq!(state.retained_source_bytes(), original.source_bytes);
    session.query("SET search_path = ''").await.unwrap();
    let refreshed = state.refresh_statement("read", &mut session).await.unwrap();
    assert!(!Arc::ptr_eq(&original, &refreshed));
    assert!(Arc::ptr_eq(
        state.portals["held"].statement.as_ref().unwrap(),
        &original
    ));
    assert!(Arc::ptr_eq(&original.source, &refreshed.source));
    assert_eq!(state.retained_source_bytes(), original.source_bytes * 2);
    let portal = &state.portals["held"];
    let (output, _) = session
        .execute_bound(&original.plan, &portal.values, portal.snapshot.as_ref())
        .await
        .unwrap();
    assert_eq!(output.rows, [vec![Value::Integer(8)]]);
    state.portals.remove("held");
    assert_eq!(state.retained_source_bytes(), original.source_bytes);
    session.query("SET search_path = public").await.unwrap();
    state.refresh_statement("read", &mut session).await.unwrap();
    assert_eq!(state.retained_source_bytes(), original.source_bytes);
}

#[tokio::test]
async fn refresh_limit_failure_preserves_cache_and_older_portals() {
    let mut session = sql::Session::new(Arc::new(Mutex::new(sql::Database::memory())));
    let mut state = State::default();
    session.query("BEGIN").await.unwrap();
    let source = format!("SELECT 1{}", " ".repeat(768 * 1024));
    for i in 0..5 {
        parse(&mut state, &mut session, &format!("s{i}"), &source).await;
    }
    bind(&mut state, &mut session, "s0", "held").await;
    let old = state.statements["s0"].clone();
    let before = state.retained_source_bytes();
    session.query("SET search_path = ''").await.unwrap();
    assert_eq!(
        state
            .refresh_statement("s0", &mut session)
            .await
            .err()
            .unwrap()
            .code,
        "54000"
    );
    assert!(Arc::ptr_eq(&old, &state.statements["s0"]));
    assert_eq!(state.retained_source_bytes(), before);
    state.portals.remove("held");
    state.refresh_statement("s0", &mut session).await.unwrap();
    assert_eq!(state.retained_source_bytes(), before);
}
