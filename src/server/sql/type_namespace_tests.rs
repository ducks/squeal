use super::*;

fn empty() -> EvaluationContext<'static> {
    EvaluationContext {
        search_path: SearchPath::Empty,
        ..Default::default()
    }
}

fn parse(sql: &str, catalog: &Catalog) -> Result<parser::Statement, SqlError> {
    parser::parse_with_path(sql, Some(catalog.enum_types()), SearchPath::Empty)
}

fn execute(sql: &str, catalog: &mut Catalog) -> Result<Output, SqlError> {
    let statement = parse(sql, catalog)?;
    engine::execute_with_context(statement, catalog, empty())
}

#[test]
fn hidden_user_types_fail_in_casts_declarations_and_typed_literals() {
    let mut catalog = Catalog::default();
    run("CREATE EXTENSION vector", &mut catalog).unwrap();
    run("CREATE TYPE public.mood AS ENUM ('quiet')", &mut catalog).unwrap();
    run(
        "CREATE TYPE public.\"mood.with.dot\" AS ENUM ('quiet')",
        &mut catalog,
    )
    .unwrap();
    for sql in [
        "SELECT 'quiet'::mood",
        "SELECT mood 'quiet'",
        "SELECT 'quiet'::\"mood.with.dot\"",
        "CREATE TABLE public.typed_row (value mood)",
        "SELECT '[1]'::halfvec",
        "SELECT halfvec '[1]'",
        "CREATE TABLE public.vector_row (value halfvec(1))",
    ] {
        assert_eq!(parse(sql, &catalog).err().unwrap().code, "42704", "{sql}");
    }
    for sql in [
        "SELECT 'quiet'::public.mood",
        "SELECT public.mood 'quiet'",
        "SELECT 'quiet'::public.\"mood.with.dot\"",
        "SELECT '[1]'::public.halfvec(1)",
        "SELECT 3::int4",
        "SELECT 3::pg_catalog.int4",
    ] {
        assert!(execute(sql, &mut catalog).is_ok(), "{sql}");
    }
    let error = execute("SELECT 'bad'::public.mood", &mut catalog)
        .err()
        .unwrap();
    assert_eq!(error.code, "22P02");
    assert_eq!(
        error.message,
        "invalid input value for enum public.mood: \"bad\""
    );
}

#[test]
fn dynamic_input_validation_observes_namespace_and_enum_error_display() {
    let mut catalog = Catalog::default();
    run("CREATE TYPE public.mood AS ENUM ('quiet')", &mut catalog).unwrap();
    for sql in [
        "SELECT pg_input_is_valid('quiet', 'mood')",
        "SELECT * FROM pg_input_error_info('quiet', 'mood')",
        "SELECT pg_input_is_valid('[1]', 'halfvec')",
    ] {
        assert_eq!(
            execute(sql, &mut catalog).err().unwrap().code,
            "42704",
            "{sql}"
        );
    }
    assert_eq!(
        execute(
            "SELECT pg_input_is_valid('quiet', 'public.mood')",
            &mut catalog
        )
        .unwrap()
        .rows,
        [vec![Value::Bool(true)]]
    );
    assert_eq!(
        execute(
            "SELECT pg_input_is_valid('bad', 'public.mood')",
            &mut catalog
        )
        .unwrap()
        .rows,
        [vec![Value::Bool(false)]]
    );
    assert_eq!(
        execute(
            "SELECT * FROM pg_input_error_info('bad', 'public.mood')",
            &mut catalog
        )
        .unwrap()
        .rows,
        [vec![
            Value::Text("invalid input value for enum public.mood: \"bad\"".into()),
            Value::Null,
            Value::Null,
            Value::Text("22P02".into())
        ]]
    );
}

#[test]
fn sequence_name_binding_honors_path_without_hiding_existing_identities() {
    let mut catalog = Catalog::default();
    run("CREATE SEQUENCE public.ns_expression_seq", &mut catalog).unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    let call = |sql: &str, path| {
        let parser::Statement::Select(select) = parser::parse(sql).unwrap() else {
            panic!("SELECT required")
        };
        sequence::call::Call::prepare(&select, &catalog, path)
    };
    for sql in [
        "SELECT nextval('ns_expression_seq')",
        "SELECT currval('ns_expression_seq')",
        "SELECT setval('ns_expression_seq', 7)",
        "SELECT nextval('ns_expression_seq'::regclass)",
    ] {
        assert_eq!(
            call(sql, SearchPath::Empty).err().unwrap().code,
            "42P01",
            "{sql}"
        );
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
    let bound = call("SELECT nextval('ns_expression_seq')", SearchPath::Public)
        .unwrap()
        .unwrap();
    let qualified = call(
        "SELECT nextval('public.ns_expression_seq')",
        SearchPath::Empty,
    )
    .unwrap()
    .unwrap();
    assert_eq!(bound.identity, qualified.identity);
    let cast = call(
        "SELECT nextval('public.ns_expression_seq'::regclass)",
        SearchPath::Empty,
    )
    .unwrap()
    .unwrap();
    assert_eq!(bound.identity, cast.identity);
    bound.validate(&catalog).unwrap();
    let oid = catalog.relation_names().names["ns_expression_seq"];
    let numeric = call(
        &format!("SELECT nextval({oid}::regclass)"),
        SearchPath::Empty,
    )
    .unwrap()
    .unwrap();
    assert_eq!(bound.identity, numeric.identity);
    assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
}

#[test]
fn sequence_defaults_resolve_before_catalog_mutation() {
    let mut catalog = Catalog::default();
    run("CREATE SEQUENCE public.ns_default_seq", &mut catalog).unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    for sql in [
        "CREATE TABLE public.bad_default (id bigint DEFAULT nextval('ns_default_seq'))",
        "CREATE TABLE public.bad_default (id bigint DEFAULT nextval('ns_default_seq'::regclass))",
    ] {
        assert_eq!(
            execute(sql, &mut catalog).err().unwrap().code,
            "42P01",
            "{sql}"
        );
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
    execute("CREATE TABLE public.good_default (id bigint DEFAULT nextval('public.ns_default_seq'::regclass))", &mut catalog).unwrap();
    execute("ALTER TABLE public.good_default ALTER COLUMN id SET DEFAULT nextval('public.ns_default_seq')", &mut catalog).unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    assert_eq!(
        execute(
            "ALTER TABLE public.good_default ALTER COLUMN id SET DEFAULT nextval('ns_default_seq')",
            &mut catalog
        )
        .err()
        .unwrap()
        .code,
        "42P01"
    );
    assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
}
