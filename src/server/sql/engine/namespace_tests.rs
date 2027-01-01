use super::*;
use crate::sql::{PreparedStatement, SearchPath, parser, run};

fn empty() -> EvaluationContext<'static> {
    EvaluationContext {
        search_path: SearchPath::Empty,
        ..Default::default()
    }
}

fn execute(sql: &str, catalog: &mut Catalog) -> Result<Output> {
    execute_with_context(parser::parse(sql)?, catalog, empty())
}

fn select(sql: &str) -> Select {
    let Statement::Select(select) = parser::parse(sql).unwrap() else {
        panic!("SELECT required")
    };
    select
}

#[test]
fn hidden_relation_failures_leave_catalog_and_rows_unchanged() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE ns_target (id int)", &mut catalog).unwrap();
    run("INSERT INTO ns_target VALUES (11)", &mut catalog).unwrap();
    run("CREATE SEQUENCE ns_sequence", &mut catalog).unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    for (sql, kind, missing) in [
        ("SELECT * FROM ns_target", "relation", "ns_target"),
        ("INSERT INTO ns_target VALUES (12)", "relation", "ns_target"),
        (
            "ALTER TABLE ns_target ALTER COLUMN id SET DEFAULT 7",
            "relation",
            "ns_target",
        ),
        ("DROP TABLE ns_target", "table", "ns_target"),
        ("DROP SEQUENCE ns_sequence", "sequence", "ns_sequence"),
        (
            "ALTER SEQUENCE ns_sequence OWNED BY public.ns_target.id",
            "relation",
            "ns_sequence",
        ),
        (
            "ALTER SEQUENCE public.ns_sequence OWNED BY ns_target.id",
            "relation",
            "ns_target",
        ),
    ] {
        let error = execute(sql, &mut catalog).err().unwrap();
        assert_eq!(error.code, "42P01", "{sql}");
        assert_eq!(
            error.message,
            format!("{kind} \"{missing}\" does not exist"),
            "{sql}"
        );
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before, "{sql}");
    }
    for sql in [
        "CREATE TABLE bare_new (id int)",
        "CREATE SEQUENCE bare_new",
        "CREATE TYPE bare_new AS ENUM ('one')",
    ] {
        let error = execute(sql, &mut catalog).err().unwrap();
        assert_eq!(error.code, "3F000", "{sql}");
        assert_eq!(error.message, "no schema has been selected to create in");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before, "{sql}");
    }
}

#[test]
fn qualified_creation_reads_joins_and_ownership_work_without_public_lookup() {
    let mut catalog = Catalog::default();
    execute(
        "CREATE TABLE public.\"name.with.dot\" (id int)",
        &mut catalog,
    )
    .unwrap();
    execute(
        "INSERT INTO public.\"name.with.dot\" VALUES (7)",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        execute("SELECT * FROM \"name.with.dot\"", &mut catalog)
            .err()
            .unwrap()
            .code,
        "42P01"
    );
    let rows = execute("SELECT a.id FROM public.\"name.with.dot\" AS a JOIN public.\"name.with.dot\" AS b ON a.id = b.id", &mut catalog).unwrap().rows;
    assert_eq!(rows, [vec![Value::Integer(7)]]);
    assert_eq!(
        execute("SELECT typname FROM pg_type WHERE oid = 23", &mut catalog)
            .unwrap()
            .rows,
        [vec![Value::Text("int4".into())]]
    );
    execute(
        "ALTER TABLE public.\"name.with.dot\" ALTER COLUMN id SET DEFAULT 9",
        &mut catalog,
    )
    .unwrap();
    execute("CREATE SEQUENCE public.ns_owned", &mut catalog).unwrap();
    execute(
        "ALTER SEQUENCE public.ns_owned OWNED BY public.\"name.with.dot\".id",
        &mut catalog,
    )
    .unwrap();
    execute("CREATE TYPE public.ns_mood AS ENUM ('quiet')", &mut catalog).unwrap();
    assert!(
        catalog
            .enum_types()
            .resolve(Some("public"), "ns_mood")
            .is_some()
    );
    execute("DROP TABLE public.\"name.with.dot\"", &mut catalog).unwrap();
    assert!(catalog.tables.is_empty());
    assert!(catalog.sequences.is_empty());
}

#[test]
fn snapshots_use_binding_path_and_reject_hidden_duplicate_spellings() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE ns_snapshot (id int)", &mut catalog).unwrap();
    run("INSERT INTO ns_snapshot VALUES (19)", &mut catalog).unwrap();
    let query = "SELECT id FROM ns_snapshot";
    let plan = PreparedStatement::prepare_with_context(
        parser::parse(query).unwrap(),
        &catalog,
        &[],
        BindingContext::default(),
    )
    .unwrap();
    let snapshot = plan.bind_snapshot(&catalog, MAX_BYTES).unwrap().unwrap();
    assert_eq!(
        plan.execute_select(snapshot.catalog(), &[], empty())
            .unwrap()
            .rows,
        [vec![Value::Integer(19)]]
    );
    assert_eq!(
        PreparedStatement::prepare_with_context(
            parser::parse(query).unwrap(),
            &catalog,
            &[],
            empty().into()
        )
        .err()
        .unwrap()
        .code,
        "42P01"
    );
    for sql in [
        query,
        "SELECT a.id FROM public.ns_snapshot AS a JOIN ns_snapshot AS b ON a.id = b.id",
    ] {
        assert_eq!(
            catalog
                .snapshot_for_select_with_path(&select(sql), MAX_BYTES, SearchPath::Empty)
                .err()
                .unwrap()
                .code,
            "42P01"
        );
    }
    let qualified = "SELECT id FROM public.ns_snapshot";
    let plan = PreparedStatement::prepare_with_context(
        parser::parse(qualified).unwrap(),
        &catalog,
        &[],
        empty().into(),
    )
    .unwrap();
    let snapshot = plan.bind_snapshot(&catalog, MAX_BYTES).unwrap().unwrap();
    assert_eq!(
        plan.execute_select(snapshot.catalog(), &[], empty())
            .unwrap()
            .rows,
        [vec![Value::Integer(19)]]
    );
}

#[test]
fn prepared_insert_and_copy_keep_resolved_targets() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE ns_write (id int)", &mut catalog).unwrap();
    let name = RelationName::new(None, "ns_write".into());
    let Statement::Insert(_, _, inputs, _, _, _) =
        parser::parse("INSERT INTO ns_write VALUES (31)").unwrap()
    else {
        panic!("INSERT required")
    };
    assert_eq!(
        prepare_insert_with_context(
            name.clone(),
            None,
            inputs.clone(),
            &catalog,
            &[],
            empty().into()
        )
        .err()
        .unwrap()
        .code,
        "42P01"
    );
    let plan = prepare_insert_with_context(
        name.clone(),
        None,
        inputs,
        &catalog,
        &[],
        BindingContext::default(),
    )
    .unwrap();
    plan.execute_with_context(&mut catalog, &[], empty())
        .unwrap();
    assert_eq!(
        prepare_insert_with_context(name.clone(), None, vec![], &catalog, &[], empty().into())
            .err()
            .unwrap()
            .code,
        "42P01"
    );
    let copy =
        prepare_insert_with_context(name, None, vec![], &catalog, &[], BindingContext::default())
            .unwrap();
    copy.with_copy_rows_with_context(vec![vec![Some("32".into())]], &catalog, empty())
        .unwrap()
        .execute_with_context(&mut catalog, &[], empty())
        .unwrap();
    assert_eq!(
        execute("SELECT id FROM public.ns_write ORDER BY id", &mut catalog)
            .unwrap()
            .rows,
        [vec![Value::Integer(31)], vec![Value::Integer(32)]]
    );
}
