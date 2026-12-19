use super::*;
use crate::sql::run;

fn typed_catalog() -> Catalog {
    let mut catalog = Catalog::default();
    run("CREATE EXTENSION hstore WITH SCHEMA public", &mut catalog).unwrap();
    catalog
}

#[test]
fn native_hstore_columns_defaults_casts_and_catalog_roundtrip() {
    let mut catalog = typed_catalog();
    run(
        "CREATE TABLE entries (id int, data hstore DEFAULT 'empty=>NULL')",
        &mut catalog,
    )
    .unwrap();
    run("INSERT INTO entries (id) VALUES (1)", &mut catalog).unwrap();
    run("INSERT INTO entries VALUES (2, 'a=>1')", &mut catalog).unwrap();
    assert_eq!(
        run("SELECT data::text FROM entries ORDER BY id", &mut catalog)
            .unwrap()
            .rows,
        vec![
            vec![Value::Text("\"empty\"=>NULL".into())],
            vec![Value::Text("\"a\"=>\"1\"".into())]
        ]
    );
    catalog.validate().unwrap();
    let encoded = serde_json::to_vec(&catalog).unwrap();
    let mut restored: Catalog = serde_json::from_slice(&encoded).unwrap();
    restored.validate().unwrap();
    assert_eq!(
        run("SELECT data FROM entries ORDER BY id", &mut restored)
            .unwrap()
            .rows,
        run("SELECT data FROM entries ORDER BY id", &mut catalog)
            .unwrap()
            .rows
    );
    restored.enums.as_mut().unwrap().hstore = None;
    assert!(restored.validate().is_err());
}

#[test]
fn hstore_casts_reject_absent_or_mismatched_identities() {
    let mut catalog = Catalog::default();
    assert_eq!(
        run("SELECT 'a=>1'::hstore", &mut catalog)
            .err()
            .unwrap()
            .code,
        "42704"
    );
    let mut catalog = typed_catalog();
    for sql in ["SELECT 1::hstore", "SELECT 'a=>1'::hstore::integer"] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42846", "{sql}");
    }
    let value = Value::Hstore(99999, crate::sql::hstore::input("a=>1").unwrap());
    assert!(!stored_value_valid(&value, Type::Hstore(16384)));
    assert!(crate::sql::parameters::validate(&[Type::Hstore(16384)], &[value]).is_err());
}

#[test]
fn hstore_installation_creates_type_functions_and_catalog_rows() {
    let mut catalog = typed_catalog();
    assert_eq!(
        run(
            "SELECT extname::text, extversion FROM pg_extension",
            &mut catalog
        )
        .unwrap()
        .rows,
        vec![vec![
            Value::Text("hstore".into()),
            Value::Text("1.8".into())
        ]]
    );
    assert_eq!(
        run(
            "SELECT typinput::text FROM pg_type WHERE typname = 'hstore'",
            &mut catalog
        )
        .unwrap()
        .rows,
        vec![vec![Value::Text("hstore_in".into())]]
    );
    for (sql, expected) in [
        (
            "SELECT fetchval('a=>1'::hstore,'a')",
            Value::Text("1".into()),
        ),
        ("SELECT exist('a=>NULL'::hstore,'a')", Value::Bool(true)),
        ("SELECT defined('a=>NULL'::hstore,'a')", Value::Bool(false)),
        (
            "SELECT hs_contains('a=>1,b=>2'::hstore,'a=>1'::hstore)",
            Value::Bool(true),
        ),
        (
            "SELECT fetchval(hs_concat('a=>1'::hstore,'a=>2'::hstore),'a')",
            Value::Text("2".into()),
        ),
        (
            "SELECT exist(delete('a=>1'::hstore,'a'::text),'a')",
            Value::Bool(false),
        ),
        (
            "SELECT hstore('a',NULL)::text",
            Value::Text("\"a\"=>NULL".into()),
        ),
        (
            "SELECT hstore_in('a=>1')::text",
            Value::Text("\"a\"=>\"1\"".into()),
        ),
    ] {
        assert_eq!(
            run(sql, &mut catalog).unwrap().rows,
            vec![vec![expected]],
            "{sql}"
        );
    }
    let before = serde_json::to_vec(&catalog).unwrap();
    assert_eq!(
        run("CREATE EXTENSION hstore", &mut catalog)
            .err()
            .unwrap()
            .code,
        "42710"
    );
    run("CREATE EXTENSION IF NOT EXISTS hstore", &mut catalog).unwrap();
    assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    for sql in [
        "CREATE EXTENSION other",
        "CREATE EXTENSION hstore WITH",
        "CREATE EXTENSION hstore VERSION '1.7'",
    ] {
        assert!(run(sql, &mut catalog).is_err(), "{sql}");
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
}

#[test]
fn hstore_catalog_charge_covers_generated_caches() {
    let catalog = typed_catalog();
    let registry = catalog.enum_types();
    let types = system_catalogs::with_enums(registry);
    let extensions = system_catalogs::extensions(registry);
    assert!(
        registry.bytes()
            >= types.metadata_bytes()
                + types.rows.bytes()
                + extensions.metadata_bytes()
                + extensions.rows.bytes()
    );
    for text in ["", "a=>1", r#""a\\b"=>"q\"z""#, "猫=>值"] {
        let value = crate::sql::hstore::input(text).unwrap();
        assert!(value.bytes() >= value.output().len() + value.encode().len());
    }
}
