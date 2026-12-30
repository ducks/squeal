use super::*;
use crate::sql::{PreparedStatement, parser, run};

fn select(sql: &str) -> Select {
    let Statement::Select(select) = parser::parse(sql).unwrap() else {
        panic!("test requires a SELECT");
    };
    select
}

#[test]
fn namespace_resolution_does_not_cross_schema_boundaries() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE public.items (id int)", &mut catalog).unwrap();
    run("INSERT INTO items VALUES (1)", &mut catalog).unwrap();
    for sql in [
        "SELECT * FROM missing.items",
        "SELECT * FROM pg_catalog.items",
        "SELECT * FROM public.pg_type",
        "SELECT * FROM \"PUBLIC\".items",
    ] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42P01", "{sql}");
    }
    assert_eq!(
        run("CREATE TABLE missing.items (id int)", &mut catalog)
            .err()
            .unwrap()
            .code,
        "3F000"
    );
    for sql in [
        "CREATE TABLE public.pg_type (id int)",
        "CREATE TABLE pg_catalog.items (id int)",
        "INSERT INTO pg_catalog.pg_type VALUES (1)",
        "DROP TABLE pg_catalog.pg_type",
        "SELECT * FROM postgres.public.items",
    ] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "0A000", "{sql}");
    }
    assert_eq!(
        run("SELECT * FROM public.items", &mut catalog)
            .unwrap()
            .rows,
        [vec![Value::Integer(1)]]
    );
}

#[test]
fn qualified_snapshot_sources_share_identity_and_keep_errors() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE public.items (id int)", &mut catalog).unwrap();
    run("INSERT INTO items VALUES (1)", &mut catalog).unwrap();
    let single = catalog
        .snapshot_for_select(&select("SELECT * FROM items"), 1 << 20)
        .unwrap();
    let joined = select("SELECT a.id, b.id FROM public.items AS a JOIN items AS b ON a.id = b.id");
    let snapshot = catalog
        .snapshot_for_select(&joined, single.payload_bytes())
        .unwrap();
    assert_eq!(snapshot.payload_bytes(), single.payload_bytes());
    assert_eq!(snapshot.catalog().tables.len(), 1);
    run("INSERT INTO public.items VALUES (2)", &mut catalog).unwrap();
    assert_eq!(
        prepare_select(joined, snapshot.catalog())
            .unwrap()
            .execute()
            .unwrap()
            .rows,
        [vec![Value::Integer(1), Value::Integer(1)]]
    );
    let invalid = select("SELECT a.id FROM items AS a, missing.items AS b");
    assert_eq!(
        catalog
            .snapshot_for_select(&invalid, 1 << 20)
            .err()
            .unwrap()
            .code,
        "42P01"
    );
}

#[test]
fn builtins_describe_real_types_without_becoming_stored_tables() {
    let mut catalog = Catalog::default();
    let rows = run(
        "SELECT oid, typname, typinput, typtype FROM pg_type WHERE oid IN (16, 2275) ORDER BY oid",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        rows.columns
            .iter()
            .map(|column| column.ty)
            .collect::<Vec<_>>(),
        [Type::Oid, Type::Name, Type::Regproc, Type::Char]
    );
    assert_eq!(
        rows.rows,
        [
            vec![
                Value::Integer(16),
                Value::Text("bool".into()),
                Value::Procedure(1242),
                Value::Byte(b'b')
            ],
            vec![
                Value::Integer(2275),
                Value::Text("cstring".into()),
                Value::Procedure(2292),
                Value::Byte(b'p')
            ],
        ]
    );
    assert_eq!(
        run("SELECT * FROM pg_range", &mut catalog).unwrap().rows,
        vec![
            vec![
                Value::Integer(3904),
                Value::Integer(23),
                Value::Integer(0),
                Value::Procedure(3922),
                Value::Integer(1978),
                Value::Procedure(3914),
                Value::Integer(4451)
            ],
            vec![
                Value::Integer(3906),
                Value::Integer(1700),
                Value::Integer(0),
                Value::Procedure(3924),
                Value::Integer(3125),
                Value::Procedure(0),
                Value::Integer(4532)
            ],
            vec![
                Value::Integer(3908),
                Value::Integer(1114),
                Value::Integer(0),
                Value::Procedure(3929),
                Value::Integer(3128),
                Value::Procedure(0),
                Value::Integer(4533)
            ],
            vec![
                Value::Integer(3910),
                Value::Integer(1184),
                Value::Integer(0),
                Value::Procedure(3930),
                Value::Integer(3127),
                Value::Procedure(0),
                Value::Integer(4534)
            ],
            vec![
                Value::Integer(3912),
                Value::Integer(1082),
                Value::Integer(0),
                Value::Procedure(3925),
                Value::Integer(3122),
                Value::Procedure(3915),
                Value::Integer(4535)
            ],
            vec![
                Value::Integer(3926),
                Value::Integer(20),
                Value::Integer(0),
                Value::Procedure(3923),
                Value::Integer(3124),
                Value::Procedure(3928),
                Value::Integer(4536)
            ]
        ]
    );
    assert!(catalog.tables.is_empty());
    assert_eq!(
        serde_json::to_value(&catalog).unwrap(),
        serde_json::json!({"views": {}, "relation_comments": {}, "routines": {"version": 1, "definitions": {}}, "enums": {"definitions": {}, "vector": "Absent"}, "namespaces": {"version": 1, "next_oid": 16384, "entries": {}}, "tables": {}, "sequences": {}, "sequence_format": 1,
            "next_sequence_id": 1, "sequence_ids": {}, "sequence_values": {}, "ownership_format": 1, "sequence_owners": {}, "relation_format": 1, "next_relation_oid": 16384, "relation_oids": {}})
    );
    catalog.validate().unwrap();
}

#[test]
fn builtin_writes_fail_before_execution_and_leave_metadata_intact() {
    let mut catalog = Catalog::default();
    let before = run(
        "SELECT oid, typname FROM pg_type ORDER BY oid",
        &mut catalog,
    )
    .unwrap()
    .rows;
    for sql in [
        "CREATE TABLE pg_type (n int)",
        "CREATE TABLE pg_range (n int)",
        "CREATE TABLE pg_collation (n int)",
        "DROP TABLE pg_catalog.pg_collation",
        "INSERT INTO pg_collation (oid) VALUES (999)",
        "DROP TABLE pg_type",
        "DROP TABLE pg_range",
        "INSERT INTO pg_type (oid) VALUES (999)",
        "INSERT INTO pg_range (rngtypid, rngsubtype) VALUES (999, 23)",
    ] {
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "0A000", "{sql}");
        assert_eq!(
            PreparedStatement::prepare(parser::parse(sql).unwrap(), &catalog, &[])
                .err()
                .unwrap()
                .code,
            "0A000",
            "{sql}",
        );
    }
    assert_eq!(
        run(
            "SELECT oid, typname FROM pg_type ORDER BY oid",
            &mut catalog
        )
        .unwrap()
        .rows,
        before
    );
    assert!(catalog.tables.is_empty());
    run("CREATE TABLE \"PG_TYPE\" (n int)", &mut catalog).unwrap();
    run("INSERT INTO \"PG_TYPE\" VALUES (7)", &mut catalog).unwrap();
    assert_eq!(
        run("SELECT n FROM \"PG_TYPE\"", &mut catalog).unwrap().rows,
        [vec![Value::Integer(7)]]
    );
}

#[test]
fn immutable_catalog_snapshots_do_not_clone_or_charge_global_rows() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE user_rows (n int)", &mut catalog).unwrap();
    run("INSERT INTO user_rows VALUES (1), (2)", &mut catalog).unwrap();
    let constant = select("SELECT 1");
    let builtin = select("SELECT typname FROM pg_type");
    let aliases =
        select("SELECT a.typname, b.typname FROM pg_type AS a JOIN pg_type AS b ON a.oid = b.oid");
    let user = select("SELECT n FROM user_rows");
    let mixed = select("SELECT u.n, t.typname FROM user_rows AS u JOIN pg_type AS t ON t.oid = 23");
    let header_bytes = catalog
        .snapshot_for_select(&constant, 1 << 20)
        .unwrap()
        .payload_bytes();
    for syntax in [&builtin, &aliases] {
        let snapshot = catalog.snapshot_for_select(syntax, header_bytes).unwrap();
        assert_eq!(snapshot.payload_bytes(), header_bytes);
        assert!(snapshot.catalog().tables.is_empty());
        snapshot.catalog().validate().unwrap();
        assert!(
            !prepare_select(syntax.clone(), snapshot.catalog())
                .unwrap()
                .execute()
                .unwrap()
                .rows
                .is_empty()
        );
    }
    let user_snapshot = catalog.snapshot_for_select(&user, 1 << 20).unwrap();
    let bytes = user_snapshot.payload_bytes();
    let mixed_snapshot = catalog.snapshot_for_select(&mixed, bytes).unwrap();
    assert_eq!(mixed_snapshot.payload_bytes(), bytes);
    assert_eq!(mixed_snapshot.catalog().tables.len(), 1);
    assert!(mixed_snapshot.inner.references_table("user_rows"));
    assert!(!mixed_snapshot.inner.references_table("pg_type"));
    assert_eq!(
        catalog
            .snapshot_for_select(&mixed, bytes - 1)
            .err()
            .unwrap()
            .code,
        "54000"
    );
    run("INSERT INTO user_rows VALUES (3)", &mut catalog).unwrap();
    assert_eq!(
        prepare_select(mixed, mixed_snapshot.catalog())
            .unwrap()
            .execute()
            .unwrap()
            .rows
            .len(),
        2
    );
}

#[test]
fn stored_catalog_collisions_fail_closed_even_for_empty_tables() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE ordinary (n int)", &mut catalog).unwrap();
    let ordinary = serde_json::to_value(&catalog).unwrap();
    for &(reserved, _) in super::super::regclass::CATALOGS {
        let mut table = ordinary["tables"]["ordinary"].clone();
        table["columns"][0]["qualifier"] = reserved.into();
        let mut data = serde_json::json!({"tables": {}});
        data["tables"][reserved] = table;
        let invalid: Catalog = serde_json::from_value(data).unwrap();
        assert!(invalid.validate().is_err(), "{reserved}");
    }
}

#[test]
fn class_snapshot_charges_and_preserves_the_relation_list_across_ddl() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE items (id int)", &mut catalog).unwrap();
    let sql = "SELECT relname FROM pg_class WHERE relnamespace = 2200";
    let syntax = select(sql);
    let snapshot = catalog.snapshot_for_select(&syntax, 1 << 20).unwrap();
    assert!(
        catalog
            .snapshot_for_select(&syntax, snapshot.payload_bytes() - 1)
            .is_err()
    );
    run("DROP TABLE items", &mut catalog).unwrap();
    assert!(run(sql, &mut catalog).unwrap().rows.is_empty());
    let original = prepare_select(syntax, snapshot.catalog())
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(original.rows, vec![vec![Value::Text("items".into())]]);
    assert!(snapshot.catalog().tables.is_empty());
}

#[test]
fn dynamic_types_do_not_override_builtin_collations() {
    let mut catalog = Catalog::default();
    for sql in [
        "CREATE TYPE mood AS ENUM ('ok')",
        "CREATE EXTENSION vector",
        "CREATE EXTENSION hstore",
    ] {
        run(sql, &mut catalog).unwrap();
    }
    let result = run(
        "SELECT typcollation FROM pg_type WHERE typname IN ('halfvec','hstore','mood','name','text','vector') ORDER BY typname",
        &mut catalog,
    ).unwrap();
    assert_eq!(
        result.rows,
        [0, 0, 0, 950, 100, 0].map(|v| vec![Value::Integer(v)])
    );
}

#[test]
fn column_snapshot_charges_and_keeps_defaults_across_ddl() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE items (id int DEFAULT 1)", &mut catalog).unwrap();
    let sql = "SELECT a.attname, d.adbin FROM pg_attribute a JOIN pg_attrdef d ON a.attrelid = d.adrelid AND a.attnum = d.adnum";
    let syntax = select(sql);
    let snapshot = catalog.snapshot_for_select(&syntax, 1 << 20).unwrap();
    assert!(
        catalog
            .snapshot_for_select(&syntax, snapshot.payload_bytes() - 1)
            .is_err()
    );
    run(
        "ALTER TABLE items ALTER COLUMN id DROP DEFAULT",
        &mut catalog,
    )
    .unwrap();
    assert!(run(sql, &mut catalog).unwrap().rows.is_empty());
    let original = prepare_select(syntax, snapshot.catalog())
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(
        original.rows,
        vec![vec![Value::Text("id".into()), Value::Text("1".into())]]
    );
    assert!(snapshot.catalog().tables.is_empty());
}

#[test]
fn index_snapshot_retains_key_order_after_drop_and_replacement() {
    let mut catalog = Catalog::default();
    run("CREATE TABLE items (id int, tenant int)", &mut catalog).unwrap();
    run(
        "ALTER TABLE items ADD CONSTRAINT pk PRIMARY KEY (tenant, id)",
        &mut catalog,
    )
    .unwrap();
    let sql = "SELECT a.attname FROM pg_index i JOIN pg_attribute a ON a.attrelid=i.indrelid AND a.attnum=ANY(i.indkey) WHERE i.indisprimary AND i.indrelid >= 16384 ORDER BY array_position(i.indkey,a.attnum)";
    let syntax = select(sql);
    let snapshot = catalog.snapshot_for_select(&syntax, 1 << 20).unwrap();
    assert!(
        catalog
            .snapshot_for_select(&syntax, snapshot.payload_bytes() - 1)
            .is_err()
    );
    run("ALTER TABLE items DROP CONSTRAINT pk", &mut catalog).unwrap();
    run(
        "ALTER TABLE items ADD CONSTRAINT pk PRIMARY KEY (id)",
        &mut catalog,
    )
    .unwrap();
    assert_eq!(
        run(sql, &mut catalog).unwrap().rows,
        vec![vec![Value::Text("id".into())]]
    );
    let original = prepare_select(syntax, snapshot.catalog())
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(
        original.rows,
        vec![
            vec![Value::Text("tenant".into())],
            vec![Value::Text("id".into())]
        ]
    );
}

#[test]
fn derived_snapshot_deduplicates_nested_relations_and_freezes_view_inputs() {
    let mut catalog = Catalog::default();
    for sql in [
        "CREATE TABLE items (id int)",
        "CREATE TABLE unrelated (x int)",
        "INSERT INTO items VALUES (7)",
        "CREATE VIEW visible AS SELECT id FROM items",
    ] {
        run(sql, &mut catalog).unwrap();
    }
    let syntax = select(
        "SELECT d.id FROM (SELECT id FROM visible UNION SELECT id FROM items) d JOIN (SELECT id FROM items) t ON d.id=t.id",
    );
    let base = catalog
        .snapshot_for_select(&select("SELECT id FROM visible"), MAX_BYTES)
        .unwrap();
    let snapshot = catalog
        .snapshot_for_select(&syntax, base.payload_bytes())
        .unwrap();
    assert_eq!(snapshot.payload_bytes(), base.payload_bytes());
    assert!(
        catalog
            .snapshot_for_select(&syntax, snapshot.payload_bytes() - 1)
            .is_err()
    );
    assert!(!snapshot.catalog().tables.contains_key("unrelated"));
    run("DROP VIEW visible", &mut catalog).unwrap();
    run("DROP TABLE items", &mut catalog).unwrap();
    let frozen = prepare_select(syntax, snapshot.catalog())
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(frozen.rows, vec![vec![Value::Integer(7)]]);
}

#[test]
fn generated_catalog_oid_indexes_cover_actual_oid_columns_and_reject_duplicates() {
    use crate::sql::regclass;
    let catalog = Catalog::default();
    let mut identities = BTreeSet::new();
    for &(name, oid) in regclass::CATALOGS {
        assert!(identities.insert(oid));
        let target = RelationName::new(None, name.into());
        if catalog.relation_identity(&target).unwrap().kind
            != relation_identity::RelationKind::Table
        {
            continue;
        }
        let relation = table(&catalog, &target).unwrap();
        let key = regclass::oid_index(name);
        assert_eq!(
            key.is_some(),
            relation.columns.iter().any(|c| c.name == "oid"),
            "{name}"
        );
        if let Some((index, oid)) = key {
            assert!(identities.insert(oid));
            assert_eq!(regclass::catalog_name(oid), Some(index));
            assert_eq!(regclass::catalog_oid(index), Some(oid));
        }
    }
    let oid = vec![Value::Integer(10)];
    let invalid =
        column_catalogs::relation("objects", &[("oid", Type::Oid)], vec![oid.clone(), oid]);
    assert_eq!(
        column_catalogs::oid_key(&invalid, "objects_oid_index")
            .err()
            .unwrap()
            .code,
        "23505"
    );
}

#[test]
fn default_oid_migration_preserves_existing_keys_and_rejects_collisions() {
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE ids (a int DEFAULT 1, b int DEFAULT 2)",
        &mut catalog,
    )
    .unwrap();
    let mut data = serde_json::to_value(&catalog).unwrap();
    let defaults = &mut data["tables"]["ids"]["defaults"];
    let existing = defaults["0"]["oid"].as_u64().unwrap() as u32;
    defaults["1"].as_object_mut().unwrap().remove("oid");
    let mut restored: Catalog = serde_json::from_value(data).unwrap();
    assert!(restored.migrate_default_oids().unwrap());
    assert!(!restored.migrate_default_oids().unwrap());
    restored.validate().unwrap();
    let defaults = &mut restored.tables.get_mut("ids").unwrap().defaults;
    assert_eq!(defaults[&0].oid, Some(existing));
    defaults.get_mut(&1).unwrap().oid = Some(existing);
    assert!(restored.validate().is_err());
}
