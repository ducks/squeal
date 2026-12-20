use super::*;
use crate::sql::run;

#[test]
fn trigram_metadata_identity_and_budget_are_validated() {
    let mut catalog = Catalog::default();
    run("CREATE EXTENSION pg_trgm", &mut catalog).unwrap();
    let extension_rows = system_catalogs::extensions(catalog.enum_types());
    let description_rows = system_catalogs::descriptions(catalog.enum_types());
    assert!(
        catalog.enum_types().bytes()
            >= extension_rows.metadata_bytes()
                + extension_rows.rows.bytes()
                + description_rows.metadata_bytes()
                + description_rows.rows.bytes()
    );
    run("CREATE EXTENSION hstore", &mut catalog).unwrap();
    run("CREATE TYPE mood AS ENUM ('happy')", &mut catalog).unwrap();
    catalog.validate().unwrap();
    let maximum = "\\\"".repeat(crate::sql::extensions::MAX_COMMENT_BYTES / 2);
    catalog.comment_extension("pg_trgm", Some(maximum)).unwrap();
    let extensions = system_catalogs::extensions(catalog.enum_types());
    let descriptions = system_catalogs::descriptions(catalog.enum_types());
    assert!(
        catalog.enum_types().bytes()
            >= extensions.metadata_bytes()
                + extensions.rows.bytes()
                + descriptions.metadata_bytes()
                + descriptions.rows.bytes()
    );
    let encoded = serde_json::to_value(&catalog).unwrap();
    for (field, value) in [
        ("format", serde_json::json!(2)),
        ("extension_oid", serde_json::json!(1)),
        ("extension_oid", serde_json::json!(u32::MAX)),
        (
            "extension_oid",
            serde_json::json!(catalog.enum_types().hstore.as_ref().unwrap().extension_oid),
        ),
        ("comment", serde_json::json!("")),
        ("comment", serde_json::json!("bad\0comment")),
    ] {
        let mut changed = encoded.clone();
        changed["enums"]["pg_trgm"][field] = value;
        let restored: Catalog = serde_json::from_value(changed).unwrap();
        assert!(restored.validate().is_err(), "{field}");
    }
    let mut changed = encoded.clone();
    changed["enums"]["pg_trgm"]["functions"]
        .as_object_mut()
        .unwrap()
        .remove("similarity");
    let restored: Catalog = serde_json::from_value(changed).unwrap();
    assert!(restored.validate().is_err());
    let mut legacy = encoded;
    legacy["enums"].as_object_mut().unwrap().remove("pg_trgm");
    let restored: Catalog = serde_json::from_value(legacy).unwrap();
    restored.validate().unwrap();
    assert!(restored.enum_types().pg_trgm.is_none());
}

#[test]
fn trigram_sql_bounds_and_array_capacity_fail_explicitly() {
    let mut catalog = Catalog::default();
    run("CREATE EXTENSION pg_trgm", &mut catalog).unwrap();
    assert_eq!(
        run("SELECT similarity('cat', 'cats')", &mut catalog)
            .unwrap()
            .rows[0][0],
        Value::Float4(crate::sql::float4::Float4::new(0.5))
    );
    let registry = catalog.enum_types();
    let installed = registry.pg_trgm.as_ref().unwrap();
    let context = EvaluationContext {
        enums: Some(registry),
        ..EvaluationContext::default()
    };
    use crate::sql::trigram_functions::{Operation, evaluate};
    let too_large = "a".repeat(crate::sql::trigram::MAX_INPUT_BYTES + 1);
    assert_eq!(
        evaluate(
            Operation::Show,
            installed.extension_oid,
            installed.functions["show_trgm"],
            &[Value::Text(too_large)],
            context
        )
        .unwrap_err()
        .code,
        "54000"
    );
    let mut words = String::new();
    for a in b'a'..=b'z' {
        for b in b'a'..=b'z' {
            for c in b'a'..=b'z' {
                words.push(a as char);
                words.push(b as char);
                words.push(c as char);
                words.push(' ');
            }
        }
    }
    assert_eq!(
        evaluate(
            Operation::Show,
            installed.extension_oid,
            installed.functions["show_trgm"],
            &[Value::Text(words)],
            context
        )
        .unwrap_err()
        .code,
        "54000"
    );
}
