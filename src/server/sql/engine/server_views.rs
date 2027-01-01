use super::{column_catalogs::relation, *};
use crate::sql::array::Element;
use std::sync::OnceLock;
pub(super) const NAMES: &[&str] = &[
    "pg_available_extensions",
    "pg_available_extension_versions",
    "pg_config",
    "pg_timezone_names",
    "pg_timezone_abbrevs",
    "pg_stat_progress_copy",
    "pg_stat_slru",
    "pg_stat_wal",
    "pg_settings",
    "pg_wait_events",
    "pg_backend_memory_contexts",
    "pg_file_settings",
    "pg_hba_file_rules",
    "pg_ident_file_mappings",
    "pg_prepared_xacts",
    "pg_stat_wal_receiver",
];
pub(super) fn fixed(name: &str) -> Option<&'static Table> {
    match name {
        "pg_wait_events" => {
            static VIEW: OnceLock<Table> = OnceLock::new();
            Some(VIEW.get_or_init(|| {
                let rows = include_str!("wait_events.txt")
                    .lines()
                    .filter(|line| !line.starts_with("//"))
                    .map(|line| line.split('\t').map(|s| Value::Text(s.into())).collect())
                    .collect();
                relation(
                    name,
                    &[
                        ("type", Type::Text),
                        ("name", Type::Text),
                        ("description", Type::Text),
                    ],
                    rows,
                )
            }))
        }
        "pg_config" => {
            static VIEW: OnceLock<Table> = OnceLock::new();
            Some(VIEW.get_or_init(|| {
                relation(
                    name,
                    &[("name", Type::Text), ("setting", Type::Text)],
                    config(),
                )
            }))
        }
        "pg_file_settings" => {
            static VIEW: OnceLock<Table> = OnceLock::new();
            Some(VIEW.get_or_init(|| {
                relation(
                    name,
                    &[
                        ("sourcefile", Type::Text),
                        ("sourceline", Type::Int4),
                        ("seqno", Type::Int4),
                        ("name", Type::Text),
                        ("setting", Type::Text),
                        ("applied", Type::Bool),
                        ("error", Type::Text),
                    ],
                    vec![],
                )
            }))
        }
        "pg_hba_file_rules" => {
            static VIEW: OnceLock<Table> = OnceLock::new();
            Some(VIEW.get_or_init(|| {
                relation(
                    name,
                    &[
                        ("rule_number", Type::Int4),
                        ("file_name", Type::Text),
                        ("line_number", Type::Int4),
                        ("type", Type::Text),
                        ("database", Type::Array(Element::Text)),
                        ("user_name", Type::Array(Element::Text)),
                        ("address", Type::Text),
                        ("netmask", Type::Text),
                        ("auth_method", Type::Text),
                        ("options", Type::Array(Element::Text)),
                        ("error", Type::Text),
                    ],
                    loopback_rules(),
                )
            }))
        }
        "pg_ident_file_mappings" => {
            static VIEW: OnceLock<Table> = OnceLock::new();
            Some(VIEW.get_or_init(|| {
                relation(
                    name,
                    &[
                        ("map_number", Type::Int4),
                        ("file_name", Type::Text),
                        ("line_number", Type::Int4),
                        ("map_name", Type::Text),
                        ("sys_name", Type::Text),
                        ("pg_username", Type::Text),
                        ("error", Type::Text),
                    ],
                    vec![],
                )
            }))
        }
        "pg_prepared_xacts" => {
            static VIEW: OnceLock<Table> = OnceLock::new();
            Some(VIEW.get_or_init(|| {
                relation(
                    name,
                    &[
                        (
                            "transaction",
                            Type::Scalar(crate::sql::discovery::Kind::Xid),
                        ),
                        ("gid", Type::Text),
                        ("prepared", Type::Timestamptz(None)),
                        ("owner", Type::Name),
                        ("database", Type::Name),
                    ],
                    vec![],
                )
            }))
        }
        "pg_stat_wal_receiver" => {
            static VIEW: OnceLock<Table> = OnceLock::new();
            Some(VIEW.get_or_init(|| {
                relation(
                    name,
                    &[
                        ("pid", Type::Int4),
                        ("status", Type::Text),
                        ("receive_start_lsn", Type::PgLsn),
                        ("receive_start_tli", Type::Int4),
                        ("written_lsn", Type::PgLsn),
                        ("flushed_lsn", Type::PgLsn),
                        ("received_tli", Type::Int4),
                        ("last_msg_send_time", Type::Timestamptz(None)),
                        ("last_msg_receipt_time", Type::Timestamptz(None)),
                        ("latest_end_lsn", Type::PgLsn),
                        ("latest_end_time", Type::Timestamptz(None)),
                        ("slot_name", Type::Text),
                        ("sender_host", Type::Text),
                        ("sender_port", Type::Int4),
                        ("conninfo", Type::Text),
                    ],
                    vec![],
                )
            }))
        }

        _ => None,
    }
}
pub(super) fn extensions(catalog: &Catalog) -> [Table; 2] {
    let mut available = vec![];
    let mut versions = vec![];
    for (name, version, comment) in [
        (
            "hstore",
            "1.8",
            "data type for storing sets of (key, value) pairs",
        ),
        (
            "pg_trgm",
            "1.6",
            "text similarity measurement and index searching based on trigrams",
        ),
        (
            "unaccent",
            "1.1",
            "text search dictionary that removes accents",
        ),
        (
            "btree_gin",
            "1.3",
            "support for indexing common datatypes in GIN",
        ),
        ("vector", "0.8.7", "vector and halfvec data types"),
    ] {
        let installed = catalog.enum_types().extension_installed(name);
        let version = Value::Text(version.into());
        available.push(vec![
            Value::Text(name.into()),
            version.clone(),
            if installed {
                version.clone()
            } else {
                Value::Null
            },
            Value::Text(comment.into()),
        ]);
        versions.push(vec![
            Value::Text(name.into()),
            version,
            Value::Bool(installed),
            Value::Bool(true),
            Value::Bool(name != "vector"),
            Value::Bool(true),
            Value::Null,
            Value::Null,
            Value::Text(comment.into()),
        ]);
    }
    [
        relation(
            "pg_available_extensions",
            &[
                ("name", Type::Name),
                ("default_version", Type::Text),
                ("installed_version", Type::Text),
                ("comment", Type::Text),
            ],
            available,
        ),
        relation(
            "pg_available_extension_versions",
            &[
                ("name", Type::Name),
                ("version", Type::Text),
                ("installed", Type::Bool),
                ("superuser", Type::Bool),
                ("trusted", Type::Bool),
                ("relocatable", Type::Bool),
                ("schema", Type::Name),
                ("requires", Type::Array(Element::Name)),
                ("comment", Type::Text),
            ],
            versions,
        ),
    ]
}
fn config() -> Vec<Vec<Value>> {
    use std::env::consts;
    let mut rows = vec![];
    let mut add =
        |name: &str, value: String| rows.push(vec![Value::Text(name.into()), Value::Text(value)]);
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            add("BINDIR", dir.display().to_string())
        }
    }
    add("VERSION", crate::sql::functions::version());
    add("PACKAGE", env!("CARGO_PKG_NAME").into());
    add("PACKAGE_VERSION", env!("CARGO_PKG_VERSION").into());
    add("LICENSE", env!("CARGO_PKG_LICENSE").into());
    add("TARGET_ARCH", consts::ARCH.into());
    add("TARGET_OS", consts::OS.into());
    add("TARGET_FAMILY", consts::FAMILY.into());
    add("TARGET_POINTER_WIDTH", usize::BITS.to_string());
    add(
        "TARGET_ENDIAN",
        if cfg!(target_endian = "little") {
            "little"
        } else {
            "big"
        }
        .into(),
    );
    add("DEBUG_ASSERTIONS", cfg!(debug_assertions).to_string());
    add("PANIC_UNWIND", cfg!(panic = "unwind").to_string());
    add(
        "COMMIT_PROFILE",
        cfg!(feature = "commit-profile").to_string(),
    );
    add(
        "FAULT_INJECTION",
        cfg!(feature = "fault-injection").to_string(),
    );
    add("MAX_COLUMNS", MAX_COLUMNS.to_string());
    add("MAX_SOURCE_COLUMNS", MAX_SOURCE_COLUMNS.to_string());
    add("MAX_RELATIONS", MAX_RELATIONS.to_string());
    add("MAX_ROWS", MAX_ROWS.to_string());
    add("MAX_TABLE_ROWS", MAX_TABLE_ROWS.to_string());
    add("MAX_CATALOG_BYTES", MAX_CATALOG_BYTES.to_string());
    add("MAX_BYTES", MAX_BYTES.to_string());
    add(
        "MAX_VARCHAR_LENGTH",
        crate::sql::varchar::MAX_LENGTH.to_string(),
    );
    add(
        "MAX_VECTOR_DIMENSIONS",
        crate::sql::vector::MAX_DIMENSIONS.to_string(),
    );
    rows
}

// The listener permits only loopback addresses and startup uses trust.
// Built-in rules have no source file or line number.
fn loopback_rules() -> Vec<Vec<Value>> {
    use crate::sql::array::{Array, Dimension};
    let all = Value::Array(Box::new(Array {
        element: Element::Text,
        dimensions: vec![Dimension {
            length: 1,
            lower: 1,
        }],
        values: vec![Value::Text("all".into())],
    }));
    [
        ("127.0.0.0", "255.0.0.0"),
        ("::1", "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (address, mask))| {
        vec![
            Value::Integer(i as i64 + 1),
            Value::Null,
            Value::Null,
            Value::Text("host".into()),
            all.clone(),
            all.clone(),
            Value::Text(address.into()),
            Value::Text(mask.into()),
            Value::Text("trust".into()),
            Value::Null,
            Value::Null,
        ]
    })
    .collect()
}

#[test]
fn extension_availability_tracks_installation() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    for installed in [false, true] {
        if installed {
            run("CREATE EXTENSION hstore", &mut catalog).unwrap();
        }
        assert_eq!(
            run(
                "SELECT installed FROM pg_available_extension_versions WHERE name='hstore'",
                &mut catalog
            )
            .unwrap()
            .rows,
            vec![vec![Value::Bool(installed)]]
        );
        assert_eq!(
            run(
                "SELECT installed_version FROM pg_available_extensions WHERE name='hstore'",
                &mut catalog
            )
            .unwrap()
            .rows,
            vec![vec![if installed {
                Value::Text("1.8".into())
            } else {
                Value::Null
            }]]
        );
    }
}
