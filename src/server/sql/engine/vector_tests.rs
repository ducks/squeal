use super::*;
use crate::sql::{
    run,
    vector_catalog::{Installation, State},
};

fn typed_catalog() -> Catalog {
    let mut catalog = Catalog::default();
    run("CREATE EXTENSION vector", &mut catalog).unwrap();
    catalog.validate().unwrap();
    catalog
}

#[test]
fn installation_exposes_executable_types_functions_and_comments() {
    let mut catalog = Catalog::default();
    assert!(
        run(
            "SELECT typname FROM pg_type WHERE typname IN ('vector','halfvec')",
            &mut catalog
        )
        .unwrap()
        .rows
        .is_empty()
    );
    for name in ["vector_in", "halfvec_in"] {
        assert_eq!(
            run(&format!("SELECT {name}(NULL,0,-1)"), &mut catalog)
                .err()
                .unwrap()
                .code,
            "42883"
        );
    }
    run("CREATE EXTENSION vector WITH SCHEMA public", &mut catalog).unwrap();
    let installed = catalog.enum_types().vector.installation().unwrap().clone();
    assert_eq!(run("SELECT typname,typinput::text FROM pg_type WHERE typname IN ('vector','halfvec') ORDER BY typname", &mut catalog).unwrap().rows,
        vec![vec![Value::Text("halfvec".into()), Value::Text("halfvec_in".into())], vec![Value::Text("vector".into()), Value::Text("vector_in".into())]]);
    assert_eq!(
        run(
            "SELECT vector_in('[1,-0]',0,2)::text,halfvec_in('[1,-0]',0,2)::text",
            &mut catalog
        )
        .unwrap()
        .rows,
        vec![vec![
            Value::Text("[1,-0]".into()),
            Value::Text("[1,-0]".into())
        ]]
    );
    assert_eq!(
        run(
            "SELECT 'vector_in'::regproc::oid,'halfvec_in'::regproc::oid",
            &mut catalog
        )
        .unwrap()
        .rows,
        vec![vec![
            Value::Integer(i64::from(installed.vector_input_oid)),
            Value::Integer(i64::from(installed.halfvec_input_oid))
        ]]
    );
    run(
        "COMMENT ON EXTENSION vector IS 'owned vectors'",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        run(
            "SELECT description FROM pg_description WHERE classoid=3079::oid",
            &mut catalog
        )
        .unwrap()
        .rows,
        vec![vec![Value::Text("owned vectors".into())]]
    );
    run("COMMENT ON EXTENSION vector IS NULL", &mut catalog).unwrap();
    assert!(
        run(
            "SELECT description FROM pg_description WHERE classoid=3079::oid",
            &mut catalog
        )
        .unwrap()
        .rows
        .is_empty()
    );
    assert_eq!(
        run("CREATE EXTENSION vector", &mut catalog)
            .err()
            .unwrap()
            .code,
        "42710"
    );
    run("CREATE EXTENSION IF NOT EXISTS vector", &mut catalog).unwrap();
    assert_eq!(
        catalog.enum_types().vector.installation().unwrap().ids(),
        installed.ids()
    );
    catalog.validate().unwrap();
}

#[test]
fn installation_rejects_legacy_and_existing_type_conflicts_atomically() {
    for setup in [
        "CREATE TYPE halfvec AS ENUM ('existing')",
        "CREATE TABLE vector (id int)",
        "CREATE SEQUENCE halfvec",
    ] {
        let mut catalog = Catalog::default();
        run(setup, &mut catalog).unwrap();
        let before = serde_json::to_vec(&catalog).unwrap();
        assert_eq!(
            run("CREATE EXTENSION vector", &mut catalog)
                .err()
                .unwrap()
                .code,
            "42710",
            "{setup}"
        );
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
    let mut legacy = Catalog::default();
    legacy.enums.as_mut().unwrap().vector = State::LegacyBootstrap;
    run("CREATE TABLE old_vectors (value halfvec)", &mut legacy).unwrap();
    run("INSERT INTO old_vectors VALUES ('[-0]')", &mut legacy).unwrap();
    assert_eq!(
        run("CREATE EXTENSION vector", &mut legacy)
            .err()
            .unwrap()
            .code,
        "42710"
    );
    assert_eq!(
        run("SELECT value::text FROM old_vectors", &mut legacy)
            .unwrap()
            .rows,
        vec![vec![Value::Text("[-0]".into())]]
    );
    assert_eq!(legacy.enum_types().vector, State::LegacyBootstrap);
}

#[test]
fn dense_vectors_execute_defaults_comparisons_and_persist_exact_bits() {
    let mut catalog = typed_catalog();
    run(
        "CREATE TABLE vectors (id int, value vector(2) DEFAULT '[0,-0]')",
        &mut catalog,
    )
    .unwrap();
    run("INSERT INTO vectors (id) VALUES (1)", &mut catalog).unwrap();
    run(
        "INSERT INTO vectors VALUES (2, '[1e-100,-1e-100]')",
        &mut catalog,
    )
    .unwrap();
    run("INSERT INTO vectors VALUES (3, '[3,4]')", &mut catalog).unwrap();
    assert_eq!(
        run("SELECT value::text FROM vectors ORDER BY id", &mut catalog)
            .unwrap()
            .rows,
        vec![
            vec![Value::Text("[0,-0]".into())],
            vec![Value::Text("[0,-0]".into())],
            vec![Value::Text("[3,4]".into())]
        ]
    );
    assert_eq!(
        run("SELECT '[0,-0]'::vector = '[-0,0]'::vector", &mut catalog)
            .unwrap()
            .rows,
        vec![vec![Value::Bool(true)]]
    );
    assert_eq!(
        run(
            "SELECT '[1]'::vector IN ('[1]'::vector, '[2]'::vector)",
            &mut catalog
        )
        .unwrap()
        .rows,
        vec![vec![Value::Bool(true)]]
    );
    assert_eq!(
        run(
            "SELECT coalesce(NULL::vector(2), '[3,4]'::vector)::text",
            &mut catalog
        )
        .unwrap()
        .rows,
        vec![vec![Value::Text("[3,4]".into())]]
    );
    assert_eq!(
        run("INSERT INTO vectors VALUES (4, '[1]')", &mut catalog)
            .err()
            .unwrap()
            .code,
        "22000"
    );
    catalog.validate().unwrap();
    let encoded = serde_json::to_vec(&catalog).unwrap();
    let mut restored: Catalog = serde_json::from_slice(&encoded).unwrap();
    restored.validate().unwrap();
    assert_eq!(serde_json::to_vec(&restored).unwrap(), encoded);
    assert_eq!(
        run("SELECT value::text FROM vectors ORDER BY id", &mut restored)
            .unwrap()
            .rows,
        run("SELECT value::text FROM vectors ORDER BY id", &mut catalog)
            .unwrap()
            .rows
    );
    restored.enums.as_mut().unwrap().vector = State::Absent;
    assert!(restored.validate().is_err());
}

#[test]
fn dense_type_modifiers_and_missing_ownership_fail_explicitly() {
    let mut catalog = Catalog::default();
    assert_eq!(
        run("SELECT NULL::vector", &mut catalog).err().unwrap().code,
        "42704"
    );
    let mut catalog = typed_catalog();
    for query in [
        "SELECT NULL::vector(0)",
        "SELECT NULL::vector(16001)",
        "SELECT NULL::vector(1,2)",
    ] {
        assert_eq!(
            run(query, &mut catalog).err().unwrap().code,
            "22023",
            "{query}"
        );
    }
    for query in [
        "SELECT 1::vector",
        "SELECT '[1]'::vector::integer",
        "SELECT '[1]'::vector::halfvec",
    ] {
        assert_eq!(
            run(query, &mut catalog).err().unwrap().code,
            "42846",
            "{query}"
        );
    }
    for query in ["SELECT '[NaN]'::vector", "SELECT '[Infinity]'::vector"] {
        assert_eq!(
            run(query, &mut catalog).err().unwrap().code,
            "22000",
            "{query}"
        );
    }
}

#[test]
fn prepared_vector_parameters_reject_removed_and_replaced_identities() {
    use crate::sql::{PreparedStatement, parser};
    let mut catalog = typed_catalog();
    let syntax = parser::parse_with_enums("SELECT $1::vector(2)", catalog.enum_types()).unwrap();
    let plan = PreparedStatement::prepare(syntax, &catalog, &[]).unwrap();
    let value = Value::Vector(crate::sql::vector::input("[1,2]").unwrap());
    assert_eq!(
        plan.execute_select(
            &catalog,
            std::slice::from_ref(&value),
            EvaluationContext::default()
        )
        .unwrap()
        .rows,
        vec![vec![value]]
    );
    assert_eq!(
        plan.execute_select(
            &catalog,
            &[Value::Vector(crate::sql::vector::input("[1]").unwrap())],
            EvaluationContext::default()
        )
        .err()
        .unwrap()
        .code,
        "22000"
    );
    catalog.enums.as_mut().unwrap().vector = State::Absent;
    assert_eq!(
        plan.execute_select(&catalog, &[Value::Null], EvaluationContext::default())
            .err()
            .unwrap()
            .code,
        "42704"
    );
    let ids = (0..5)
        .map(|_| catalog.reserve_relation_oid().unwrap())
        .collect::<Vec<_>>();
    catalog.enums.as_mut().unwrap().vector = State::Installed(Installation::new(&ids).unwrap());
    assert_eq!(
        plan.execute_select(&catalog, &[Value::Null], EvaluationContext::default())
            .err()
            .unwrap()
            .code,
        "42704"
    );
}

#[test]
fn vector_wal_delta_preserves_sql_equal_but_distinct_zero_bits() {
    let mut before = typed_catalog();
    run("CREATE TABLE vectors (value vector(1))", &mut before).unwrap();
    let mut after = before.clone();
    run("INSERT INTO vectors VALUES ('[0]')", &mut before).unwrap();
    run("INSERT INTO vectors VALUES ('[-0]')", &mut after).unwrap();
    assert_eq!(
        run("SELECT value FROM vectors", &mut before).unwrap().rows,
        run("SELECT value FROM vectors", &mut after).unwrap().rows
    );
    let bytes = serde_json::to_vec(&after.delta_from(&before, 1)).unwrap();
    let delta: CatalogDelta = serde_json::from_slice(&bytes).unwrap();
    let mut recovered = delta.apply(&before).unwrap();
    assert_eq!(
        run("SELECT value::text FROM vectors", &mut recovered)
            .unwrap()
            .rows,
        vec![vec![Value::Text("[-0]".into())]]
    );
}
