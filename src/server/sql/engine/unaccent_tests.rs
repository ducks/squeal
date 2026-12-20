use super::*;
use crate::sql::run;

#[test]
fn unaccent_metadata_identity_and_budget_are_validated() {
    let mut catalog = Catalog::default();
    run("CREATE EXTENSION unaccent", &mut catalog).unwrap();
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
    run("CREATE EXTENSION pg_trgm", &mut catalog).unwrap();
    run("CREATE TYPE mood AS ENUM ('happy')", &mut catalog).unwrap();
    catalog.validate().unwrap();
    let maximum = "\\\"".repeat(crate::sql::extensions::MAX_COMMENT_BYTES / 2);
    catalog
        .comment_extension("unaccent", Some(maximum))
        .unwrap();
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
        (
            "extension_oid",
            serde_json::json!(catalog.enum_types().pg_trgm.as_ref().unwrap().extension_oid),
        ),
        ("comment", serde_json::json!("")),
        ("comment", serde_json::json!("bad\0comment")),
    ] {
        let mut changed = encoded.clone();
        changed["enums"]["unaccent"][field] = value;
        let restored: Catalog = serde_json::from_value(changed).unwrap();
        assert!(restored.validate().is_err(), "{field}");
    }
    let mut changed = encoded.clone();
    changed["enums"]["unaccent"]["functions"]
        .as_object_mut()
        .unwrap()
        .remove("unaccent");
    let restored: Catalog = serde_json::from_value(changed).unwrap();
    assert!(restored.validate().is_err());
    let mut legacy = encoded;
    legacy["enums"].as_object_mut().unwrap().remove("unaccent");
    let restored: Catalog = serde_json::from_value(legacy).unwrap();
    restored.validate().unwrap();
    assert!(restored.enum_types().unaccent.is_none());
}

#[test]
fn unaccent_bound_identity_and_limits_survive_catalog_roundtrip() {
    let mut catalog = Catalog::default();
    run("CREATE EXTENSION unaccent", &mut catalog).unwrap();
    let restored: Catalog = serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
    restored.validate().unwrap();
    assert_eq!(
        catalog.enum_types().unaccent,
        restored.enum_types().unaccent
    );
    let registry = restored.enum_types();
    let installed = registry.unaccent.as_ref().unwrap();
    let context = EvaluationContext {
        enums: Some(registry),
        ..EvaluationContext::default()
    };
    use crate::sql::unaccent_functions::evaluate;
    let call = |text| {
        evaluate(
            installed.extension_oid,
            installed.functions["unaccent"],
            &[Value::Text(text)],
            context,
        )
    };
    assert_eq!(
        call("Hôtel Æsir".into()).unwrap(),
        Value::Text("Hotel AEsir".into())
    );
    assert_eq!(
        call("a".repeat(crate::sql::unaccent::MAX_BYTES + 1))
            .unwrap_err()
            .code,
        "54000"
    );
    assert_eq!(
        call("½".repeat(crate::sql::unaccent::MAX_BYTES / 2))
            .unwrap_err()
            .code,
        "54000"
    );
    assert_eq!(call("bad\0text".into()).unwrap_err().code, "22021");
    assert_eq!(
        evaluate(
            installed.extension_oid,
            installed.functions["unaccent"] + 1,
            &[Value::Null],
            context
        )
        .unwrap_err()
        .code,
        "42704"
    );
}
