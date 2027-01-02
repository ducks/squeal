mod descriptions;
use super::{Column, Table, Type, Value};
use crate::sql::aggregate_catalog;
use crate::sql::type_metadata;
use std::sync::OnceLock;

pub(super) fn is_reserved(name: &str) -> bool {
    super::super::regclass::catalog_oid(name).is_some()
}

pub(super) fn classes(catalog: &super::Catalog) -> Table {
    let unlogged = catalog.unlogged_names();
    let mut index_options = std::collections::BTreeMap::new();
    let mut methods = std::collections::BTreeMap::new();
    let mut referenced = std::collections::BTreeSet::new();
    let mut partitioned_indexes = std::collections::BTreeSet::new();
    let mut index_owners = std::collections::BTreeMap::new();
    for (name, table) in &catalog.tables {
        if let Some(id) = catalog.relation_oids.get(name) {
            let owner = catalog.relation_owner(*id);
            for index in table.index_names() {
                if catalog.partitioned(name) {
                    partitioned_indexes.insert(index);
                }
                index_owners.insert(index, owner);
            }
        }
        referenced.extend(table.foreign_keys.iter().map(|fk| fk.parent));
        for index in &table.ordered_indexes {
            let opts = super::index::options(index.dedup.as_deref(), index.fillfactor);
            if !opts.is_empty() {
                index_options.insert(index.name.as_ref(), opts);
            }
        }
        for index in &table.unique_indexes {
            if index.dedup.is_some() {
                index_options.insert(
                    index.name.as_str(),
                    super::index::options(index.dedup.as_deref(), None),
                );
            }
        }
        for index in &table.gist_indexes {
            methods.insert(
                index.name.as_str(),
                index
                    .alias
                    .map_or(if index.partitioned { 4000 } else { 783 }, Into::into),
            );
        }
        for index in &table.brin_indexes {
            methods.insert(index.name.as_str(), 3580);
            if let Some(pages) = index.pages_per_range {
                index_options.insert(
                    index.name.as_str(),
                    vec![format!("pages_per_range={pages}")],
                );
            }
        }
        for index in &table.gin_indexes {
            let options = index.storage_options();
            if !options.is_empty() {
                index_options.insert(index.name.as_str(), options);
            }
            methods.insert(index.name.as_str(), if index.hash { 405 } else { 2742 });
        }
    }
    let row = |name: &str,
               oid: u32,
               namespace,
               kind,
               options: Option<&[String]>,
               composite: Option<u32>| {
        let table = catalog
            .descriptor(name)
            .filter(|_| namespace == 2200 || catalog.temporary.is_some());
        let indexed = table.is_some_and(|t| {
            t.primary_key.is_some()
                || !t.unique_indexes.is_empty()
                || !t.ordered_indexes.is_empty()
                || !t.gin_indexes.is_empty()
                || !t.gist_indexes.is_empty()
                || !t.brin_indexes.is_empty()
        });
        let method = match kind {
            b'r' | b'p' | b'm' => table
                .and_then(|t| t.options.as_ref()?.method)
                .map_or(if kind == b'p' { 0 } else { 2 }, i64::from),
            b't' => 2,
            b'i' | b'I' => methods.get(name).copied().unwrap_or(403),
            _ => 0,
        };
        let estimates = catalog.estimates(oid, name, kind == b'i' && namespace != 11);
        vec![
            Value::Integer(oid.into()),
            Value::Text(
                super::scoped::unpack(name)
                    .map_or(name, |(_, name)| name)
                    .into(),
            ),
            Value::Integer(super::scoped::unpack(name).map_or(namespace, |(oid, _)| oid.into())),
            Value::Byte(kind),
            Value::Integer(
                catalog
                    .tables
                    .get(name)
                    .and_then(|t| t.tablespace)
                    .unwrap_or(0)
                    .into(),
            ),
            Value::Float4(super::super::float4::Float4::new(estimates.tuples)),
            if kind == b'i' {
                Value::Null
            } else {
                catalog.namespaces.acls.relation(oid)
            },
            // Index generations begin with the relation OID. An in-place
            // rebuild replaces storage while preserving logical identity.
            if kind == b'i' && namespace != 11 {
                Value::Integer(catalog.index_nodes.get(&oid).copied().unwrap_or(oid).into())
            } else if namespace != 11 && matches!(kind, b'r' | b'm' | b'S' | b't') {
                Value::Integer(oid.into())
            } else if matches!(kind, b'v' | b'f' | b'I' | b'p')
                || matches!(
                    oid,
                    1213 | 1247 | 1249 | 1255 | 1259 | 1260 | 2697 | 2703 | 2690 | 2662 | 2677
                )
            {
                Value::Integer(0)
            } else {
                Value::Null
            },
            Value::Integer(
                catalog
                    .enum_types()
                    .base
                    .tables
                    .get(name)
                    .copied()
                    .unwrap_or_default()
                    .into(),
            ),
            Value::Integer(method),
            Value::Integer(
                table
                    .and_then(|t| t.options.as_ref()?.toast_oid)
                    .map(i64::from)
                    .or_else(|| {
                        crate::sql::regclass::bootstrap::TOAST
                            .iter()
                            .find_map(|&(id, toast)| (id == oid).then_some(i64::from(toast)))
                    })
                    .unwrap_or(0),
            ),
            Value::Bool(indexed || kind == b't' || (namespace == 11 && kind == b'r')),
            Value::Byte(if namespace != 11 && catalog.temporary.is_some() {
                b't'
            } else if namespace != 11 && unlogged.contains(name) {
                b'u'
            } else {
                b'p'
            }),
            Value::Integer(table.map_or(0, |t| t.checks.len() as i64)),
            Value::Bool(kind == b'v' || table.is_some_and(|t| !t.rules.is_empty())),
            Value::Bool(
                referenced.contains(&oid)
                    || table.is_some_and(|t| !t.triggers.is_empty() || !t.foreign_keys.is_empty()),
            ),
            Value::Bool(false), // Row security is unavailable.
            Value::Bool(false),
            Value::Byte(if matches!(kind, b'r' | b'p') && namespace != 11 {
                table.map_or(b'd', Table::replica_mode)
            } else {
                b'n'
            }),
            Value::Bool(
                catalog.partitions.children.contains_key(name)
                    || catalog.partitions.indexes.contains_key(name),
            ),
            if let Some(option) = index_options.get(name) {
                super::reloptions::array(option)
            } else if let Some(values) = options {
                super::reloptions::array(values)
            } else if let Some(opts) = table.and_then(|t| t.options.as_deref()) {
                super::reloptions::array(&opts.main)
            } else if table.is_some_and(|t| t.autovacuum_disabled) {
                super::reloptions::array(&["autovacuum_enabled=false".into()])
            } else {
                Value::Null
            },
            Value::Integer(
                index_owners
                    .get(name)
                    .copied()
                    .unwrap_or_else(|| catalog.relation_owner(oid))
                    .into(),
            ),
            Value::Bool(
                catalog.has_children(name)
                    || catalog
                        .temporary
                        .as_ref()
                        .is_some_and(|t| t.had_children.contains(&oid)),
            ),
            catalog
                .partitions
                .children
                .get(name)
                .map_or(Value::Null, |(parent, lo, hi)| {
                    Value::Text(if catalog.partitions.roots.contains_key(parent) {
                        format!("FOR VALUES WITH (modulus {lo}, remainder {hi})")
                    } else if catalog.partitions.defaults.contains(name) {
                        "DEFAULT".into()
                    } else if let Some(bound) = catalog.partitions.tuple_bounds.get(name) {
                        bound.definition()
                    } else if let Some(bounds) = catalog.partitions.text_bounds.get(name) {
                        let values = bounds
                            .iter()
                            .map(|v| {
                                v.as_ref().map_or_else(
                                    || "NULL".into(),
                                    |s| format!("'{}'", s.replace("'", "''")),
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("FOR VALUES IN ({values})")
                    } else if catalog.partitions.lists.contains(parent) {
                        format!(
                            "FOR VALUES IN ({})",
                            (*lo..*hi)
                                .map(|v| v.to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    } else {
                        format!("FOR VALUES FROM ({lo}) TO ({hi})")
                    })
                }),
            Value::Integer(super::column_catalogs::attribute_count(
                catalog, name, oid, kind,
            )),
            Value::Integer(
                composite
                    .or_else(|| {
                        catalog
                            .enum_types()
                            .base
                            .row_types
                            .get(name)
                            .filter(|(rel, _)| *rel == oid)
                            .map(|(_, ty)| *ty)
                    })
                    .unwrap_or_else(|| type_metadata::row_type(oid))
                    .into(),
            ),
            Value::Integer(estimates.pages.into()),
            Value::Integer(estimates.visible.into()),
            Value::Integer(estimates.frozen.into()),
            Value::Bool(!catalog.unpopulated.contains(&oid)),
            Value::Integer(0), // no transient rewrite heap
        ]
    };
    let builtins = super::super::regclass::CATALOGS.iter().map(|&(name, oid)| {
        row(
            name,
            oid,
            11,
            if name == super::super::regclass::NUMA_VIEW
                || super::server_views::NAMES.contains(&name)
                || matches!(name, "pg_stats" | "pg_roles" | "pg_indexes")
            {
                b'v'
            } else {
                b'r'
            },
            None,
            None,
        )
    });
    let indexes = crate::sql::regclass::bootstrap::PRIMARY
        .iter()
        .map(|p| row(p.name, p.index, 11, b'i', None, None));
    let public = catalog.relation_oids.iter().map(|(name, &oid)| {
        let kind = if catalog.materialized(name) {
            b'm'
        } else if catalog.partitioned(name) {
            b'p'
        } else if catalog.tables.contains_key(name) {
            b'r'
        } else if catalog.is_foreign_table(name) {
            b'f'
        } else if catalog.sequences.contains_key(name) {
            b'S'
        } else if catalog.views.contains_key(name) {
            b'v'
        } else if partitioned_indexes.contains(name.as_str()) {
            b'I'
        } else {
            b'i'
        };
        row(
            name,
            oid,
            catalog
                .temporary
                .as_ref()
                .map_or(2200, |t| i64::from(t.namespace)),
            kind,
            None,
            None,
        )
    });
    Table {
        tablespace: None,
        heap: None,
        unlogged: false,
        autovacuum_disabled: false,
        options: None,
        estimated_rows: None,
        null_counts: None,
        attribute_stats: Vec::new(),
        primary_key: None,
        parents: Vec::new(),
        inherited_slots: Vec::new(),
        dropped_slots: Vec::new(),
        declared_local: Vec::new(),
        foreign_keys: Vec::new(),
        triggers: Vec::new(),
        rules: Vec::new(),
        unique_indexes: Vec::new(),
        ordered_indexes: Vec::new(),
        gist_indexes: Vec::new(),
        brin_indexes: Vec::new(),
        gin_indexes: Vec::new(),
        checks: Default::default(),
        not_null: Default::default(),
        constraint_oids: Default::default(),
        replica: None,
        not_null_format: Some(1),
        not_null_names: Some(Default::default()),
        defaults: Default::default(),
        columns: columns(
            "pg_class",
            &[
                ("oid", Type::Oid),
                ("relname", Type::Name),
                ("relnamespace", Type::Oid),
                ("relkind", Type::Char),
                ("reltablespace", Type::Oid),
                ("reltuples", Type::Float4),
                ("relacl", Type::AclArray),
                ("relfilenode", Type::Oid),
                ("reloftype", Type::Oid),
                ("relam", Type::Oid),
                ("reltoastrelid", Type::Oid),
                ("relhasindex", Type::Bool),
                ("relpersistence", Type::Char),
                ("relchecks", Type::Int2),
                ("relhasrules", Type::Bool),
                ("relhastriggers", Type::Bool),
                ("relrowsecurity", Type::Bool),
                ("relforcerowsecurity", Type::Bool),
                ("relreplident", Type::Char),
                ("relispartition", Type::Bool),
                ("reloptions", Type::Array(crate::sql::array::Element::Text)),
                ("relowner", Type::Oid),
                ("relhassubclass", Type::Bool),
                ("relpartbound", Type::PgNodeTree),
                ("relnatts", Type::Int2),
                ("reltype", Type::Oid),
                ("relpages", Type::Int4),
                ("relallvisible", Type::Int4),
                ("relallfrozen", Type::Int4),
                ("relispopulated", Type::Bool),
                ("relrewrite", Type::Oid),
            ],
        ),
        rows: builtins
            .chain(
                crate::sql::regclass::bootstrap::TOAST
                    .iter()
                    .map(|&(parent, id)| {
                        row(&format!("pg_toast_{parent}"), id, 99, b't', None, None)
                    }),
            )
            .chain(indexes)
            .chain(public)
            .chain(
                catalog
                    .enum_types()
                    .definitions
                    .iter()
                    .filter_map(|(&oid, d)| {
                        let mut values = row(
                            &d.name,
                            d.relation?,
                            d.composite_schema
                                .as_ref()
                                .and_then(|schema| catalog.namespaces.oid(schema))
                                .unwrap_or(2200)
                                .into(),
                            b'c',
                            None,
                            Some(oid),
                        );
                        values[21] = Value::Integer(catalog.relation_owner(oid).into());
                        Some(values)
                    }),
            )
            .chain(catalog.tables.iter().filter_map(|(name, t)| {
                let opts = t.options.as_ref()?;
                let oid = opts.toast_oid?;
                let parent = catalog.relation_oids.get(name)?;
                let mut values = row(
                    &format!("pg_toast_{parent}"),
                    oid,
                    99,
                    b't',
                    Some(&opts.toast),
                    None,
                );
                // The toast relation follows the owner through heap rewrites.
                values[9] = Value::Integer(opts.method.unwrap_or(2).into());
                Some(values)
            }))
            .chain(catalog.tables.iter().filter_map(|(name, table)| {
                let opts = table.options.as_ref()?;
                let oid = opts.toast_index?;
                let parent = catalog.relation_oids.get(name)?;
                let mut values = row(
                    &format!("pg_toast_{parent}_index"),
                    oid,
                    99,
                    b'i',
                    None,
                    None,
                );
                values[24] = Value::Integer(2);
                values[9] = Value::Integer(403);
                values[7] = Value::Integer(opts.toast_node.unwrap_or(oid).into());
                values[21] = Value::Integer(catalog.relation_owner(*parent).into());
                Some(values)
            }))
            .chain(catalog.namespaces.scoped.values().map(|entry| {
                row(
                    &entry.name,
                    entry.oid,
                    i64::from(entry.namespace),
                    b'r',
                    None,
                    None,
                )
            }))
            .collect::<Vec<_>>()
            .into(),
    }
}

pub(super) fn table(name: &str) -> Option<&'static Table> {
    if let Some(view) = super::server_views::fixed(name) {
        return Some(view);
    }
    static PUBLICATIONS: OnceLock<Table> = OnceLock::new();
    static AGGREGATES: OnceLock<Table> = OnceLock::new();
    static CONVERSIONS: OnceLock<Table> = OnceLock::new();
    static PUBLICATION_NAMESPACES: OnceLock<Table> = OnceLock::new();
    static PUBLICATION_RELATIONS: OnceLock<Table> = OnceLock::new();
    static ACCESS_METHODS: OnceLock<Table> = OnceLock::new();
    static COLLATIONS: OnceLock<Table> = OnceLock::new();
    static TYPES: OnceLock<Table> = OnceLock::new();
    static RANGES: OnceLock<Table> = OnceLock::new();
    static EXTENSIONS: OnceLock<Table> = OnceLock::new();
    static DESCRIPTIONS: OnceLock<Table> = OnceLock::new();
    match name {
        "pg_conversion" => Some(CONVERSIONS.get_or_init(|| {
            use crate::sql::conversion_catalog;
            super::column_catalogs::relation(
                "pg_conversion",
                conversion_catalog::FIELDS,
                conversion_catalog::rows(),
            )
        })),
        "pg_aggregate" => Some(AGGREGATES.get_or_init(|| {
            let mut fields = aggregate_catalog::FIELDS.to_vec();
            fields.extend([("tableoid", Type::Oid), ("ctid", crate::sql::tid::TYPE)]);
            let mut rows = aggregate_catalog::rows();
            // This immutable catalog occupies one logical page. Tuple offsets
            // identify positions within Squeal's own aggregate inventory.
            for (offset, row) in rows.iter_mut().enumerate() {
                row.push(Value::Integer(2600));
                row.push(Value::Tid(
                    0,
                    u16::try_from(offset + 1).expect("aggregate page overflow"),
                ));
            }
            super::column_catalogs::relation("pg_aggregate", &fields, rows)
        })),
        "pg_publication" => Some(PUBLICATIONS.get_or_init(|| {
            super::column_catalogs::relation(
                "pg_publication",
                &[
                    ("oid", Type::Oid),
                    ("pubname", Type::Name),
                    ("pubowner", Type::Oid),
                    ("puballtables", Type::Bool),
                    ("pubinsert", Type::Bool),
                    ("pubupdate", Type::Bool),
                    ("pubdelete", Type::Bool),
                    ("pubtruncate", Type::Bool),
                    ("pubviaroot", Type::Bool),
                    ("pubgencols", Type::Char),
                ],
                vec![],
            )
        })),
        "pg_publication_namespace" => Some(PUBLICATION_NAMESPACES.get_or_init(|| {
            super::column_catalogs::relation(
                "pg_publication_namespace",
                &[
                    ("oid", Type::Oid),
                    ("pnpubid", Type::Oid),
                    ("pnnspid", Type::Oid),
                ],
                vec![],
            )
        })),
        "pg_publication_rel" => Some(PUBLICATION_RELATIONS.get_or_init(|| {
            super::column_catalogs::relation(
                "pg_publication_rel",
                &[
                    ("oid", Type::Oid),
                    ("prpubid", Type::Oid),
                    ("prrelid", Type::Oid),
                    ("prqual", Type::PgNodeTree),
                    (
                        "prattrs",
                        Type::Scalar(crate::sql::discovery::Kind::Int2Vector),
                    ),
                ],
                vec![],
            )
        })),
        "pg_description" => {
            Some(DESCRIPTIONS.get_or_init(|| descriptions(super::super::enums::empty_registry())))
        }
        "pg_am" => Some(ACCESS_METHODS.get_or_init(|| {
            super::column_catalogs::relation(
                "pg_am",
                &[
                    ("oid", Type::Oid),
                    ("amname", Type::Name),
                    ("amhandler", Type::Regproc),
                    ("amtype", Type::Char),
                ],
                type_metadata::ACCESS_METHODS
                    .iter()
                    .map(|&(oid, name, handler, kind)| {
                        vec![
                            Value::Integer(oid.into()),
                            Value::Text(name.into()),
                            Value::Procedure(handler),
                            Value::Byte(kind),
                        ]
                    })
                    .collect(),
            )
        })),
        "pg_collation" => Some(COLLATIONS.get_or_init(collations)),
        "pg_type" => Some(TYPES.get_or_init(type_catalog)),
        "pg_extension" => {
            Some(EXTENSIONS.get_or_init(|| extensions(super::super::enums::empty_registry())))
        }
        "pg_range" => Some(RANGES.get_or_init(|| {
            Table {
                tablespace: None,
                heap: None,
                unlogged: false,
                autovacuum_disabled: false,
                options: None,
                estimated_rows: None,
                null_counts: None,
                attribute_stats: Vec::new(),
                primary_key: None,
                parents: Vec::new(),
                inherited_slots: Vec::new(),
                dropped_slots: Vec::new(),
                declared_local: Vec::new(),
                foreign_keys: Vec::new(),
                triggers: Vec::new(),
                rules: Vec::new(),
                unique_indexes: Vec::new(),
                ordered_indexes: Vec::new(),
                gist_indexes: Vec::new(),
                brin_indexes: Vec::new(),
                gin_indexes: Vec::new(),
                checks: Default::default(),
                not_null: Default::default(),
                constraint_oids: Default::default(),
                replica: None,
                not_null_format: Some(1),
                not_null_names: Some(Default::default()),
                defaults: Default::default(),
                columns: columns(
                    "pg_range",
                    &[
                        ("rngtypid", Type::Oid),
                        ("rngsubtype", Type::Oid),
                        ("rngcollation", Type::Oid),
                        ("rngsubdiff", Type::Regproc),
                        ("rngsubopc", Type::Oid),
                        ("rngcanonical", Type::Regproc),
                        ("rngmultitypid", Type::Oid),
                    ],
                ),
                rows: std::iter::once((3904, 23))
                    .chain(
                        super::super::ranges::KINDS
                            .into_iter()
                            .map(|kind| (kind.oid(), kind.subtype().oid())),
                    )
                    .map(|(oid, subtype)| {
                        range_row(
                            oid as u32,
                            subtype,
                            0,
                            match oid {
                                3904 => 3922,
                                3906 => 3924,
                                3908 => 3929,
                                3910 => 3930,
                                3912 => 3925,
                                3926 => 3923,
                                _ => unreachable!(),
                            },
                        )
                    })
                    .collect::<Vec<_>>()
                    .into(),
            }
        })),
        _ => None,
    }
}

pub(super) fn numa_columns(relation: &str) -> Vec<Column> {
    columns(
        relation,
        &[
            ("name", Type::Text),
            ("numa_node", Type::Int4),
            ("size", Type::Int8),
        ],
    )
}

fn columns(relation: &str, definitions: &[(&str, Type)]) -> Vec<Column> {
    definitions
        .iter()
        .map(|(name, ty)| Column {
            qualifier: Some(relation.into()),
            name: (*name).into(),
            ty: *ty,
        })
        .collect()
}

const DEFAULT_COLLATION: u32 = 100;
const C_COLLATION: u32 = 950;

pub(super) fn collation(ty: Type) -> u32 {
    use super::super::{discovery::Kind, domains::Domain};
    match ty {
        Type::Array(element) => collation(element.ty()),
        Type::Collated(crate::sql::collation::Locale::C) => C_COLLATION,
        Type::Collated(crate::sql::collation::Locale::Utf8) => 811,
        Type::Collated(crate::sql::collation::Locale::Unicode) => 6411,
        Type::Domain(Domain::UserVarchar(_) | Domain::UserText(_))
        | Type::Text
        | Type::Character(_)
        | Type::Varchar(_)
        | Type::Scalar(Kind::Bpchar) => DEFAULT_COLLATION,
        // information_schema explicitly uses C even for its varchar domains.
        Type::Name
        | Type::Domain(Domain::CharacterData | Domain::SqlIdentifier | Domain::YesOrNo) => {
            C_COLLATION
        }
        _ => 0,
    }
}

fn collations() -> Table {
    let row = |oid: u32, name: &str, provider, locale: Value| {
        vec![
            Value::Integer(oid.into()),
            Value::Text(name.into()),
            Value::Integer(11),
            Value::Integer(10),
            Value::Byte(provider),
            Value::Bool(true),
            Value::Integer(-1),
            locale.clone(),
            locale,
            Value::Null,
            Value::Null,
            Value::Null,
        ]
    };
    let builtin = |oid, name, locale: &str| {
        let mut fields = row(oid, name, b'b', Value::Null);
        fields[6] = Value::Integer(6);
        fields[9] = Value::Text(locale.into());
        fields[11] = Value::Text("1".into());
        fields
    };
    Table {
        tablespace: None,
        heap: None,
        unlogged: false,
        autovacuum_disabled: false,
        options: None,
        estimated_rows: None,
        null_counts: None,
        attribute_stats: Vec::new(),
        primary_key: None,
        parents: Vec::new(),
        inherited_slots: Vec::new(),
        dropped_slots: Vec::new(),
        declared_local: Vec::new(),
        foreign_keys: Vec::new(),
        triggers: Vec::new(),
        rules: Vec::new(),
        unique_indexes: Vec::new(),
        ordered_indexes: Vec::new(),
        gist_indexes: Vec::new(),
        brin_indexes: Vec::new(),
        gin_indexes: Vec::new(),
        checks: Default::default(),
        not_null: Default::default(),
        constraint_oids: Default::default(),
        replica: None,
        not_null_format: Some(1),
        not_null_names: Some(Default::default()),
        defaults: Default::default(),
        columns: columns(
            "pg_collation",
            &[
                ("oid", Type::Oid),
                ("collname", Type::Name),
                ("collnamespace", Type::Oid),
                ("collowner", Type::Oid),
                ("collprovider", Type::Char),
                ("collisdeterministic", Type::Bool),
                ("collencoding", Type::Int4),
                ("collcollate", Type::Text),
                ("collctype", Type::Text),
                ("colllocale", Type::Text),
                ("collicurules", Type::Text),
                ("collversion", Type::Text),
            ],
        ),
        rows: vec![
            row(DEFAULT_COLLATION, "default", b'd', Value::Null),
            row(C_COLLATION, "C", b'c', Value::Text("C".into())),
            row(951, "POSIX", b'c', Value::Text("POSIX".into())),
            builtin(811, "pg_c_utf8", "C.UTF-8"),
            builtin(6411, "pg_unicode_fast", "PG_UNICODE_FAST"),
        ]
        .into(),
    }
}

fn builtin_array(ty: Type) -> i32 {
    // Some pinned catalog identities have no executable array codec yet.
    // These OIDs are the array_type_oid fields from pg_type.dat.
    if let Some(element) = super::super::array::Element::from_element_oid(ty.oid().into()) {
        return element.oid();
    }
    type_metadata::array_oid(ty.oid() as u32) as i32
}

fn type_catalog() -> Table {
    let inputs = super::super::functions::input_functions();

    Table {
        tablespace: None,
        heap: None,
        unlogged: false,
        autovacuum_disabled: false,
        options: None,
        estimated_rows: None,
        null_counts: None,
        attribute_stats: Vec::new(),
        primary_key: None,
        parents: Vec::new(),
        inherited_slots: Vec::new(),
        dropped_slots: Vec::new(),
        declared_local: Vec::new(),
        foreign_keys: Vec::new(),
        triggers: Vec::new(),
        rules: Vec::new(),
        unique_indexes: Vec::new(),
        ordered_indexes: Vec::new(),
        gist_indexes: Vec::new(),
        brin_indexes: Vec::new(),
        gin_indexes: Vec::new(),
        checks: Default::default(),
        not_null: Default::default(),
        constraint_oids: Default::default(),
        replica: None,
        not_null_format: Some(1),
        not_null_names: Some(Default::default()),
        defaults: Default::default(),
        columns: columns(
            "pg_type",
            &[
                &[
                    ("oid", Type::Oid),
                    ("typname", Type::Name),
                    ("typelem", Type::Oid),
                    ("typdelim", Type::Char),
                    ("typinput", Type::Regproc),
                    ("typtype", Type::Char),
                    ("typbasetype", Type::Oid),
                    ("typcollation", Type::Oid),
                    ("typowner", Type::Oid),
                    ("typrelid", Type::Oid),
                    ("typacl", Type::AclArray),
                    ("typnamespace", Type::Oid),
                    ("typlen", Type::Int2),
                    ("typarray", Type::Oid),
                ][..],
                &type_metadata::FIELDS,
            ]
            .concat(),
        ),
        rows: {
            let mut rows = inputs
                .map(|(ty, input)| {
                    let kind = match ty {
                        Type::Composite(_) => b'c',
                        Type::Domain(_) => b'd',
                        Type::Any
                        | Type::Record
                        | Type::Internal
                        | Type::Void
                        | Type::Cstring
                        | Type::AnyArray
                        | Type::AnyRange
                        | Type::AnyCompatible
                        | Type::AnyCompatibleArray
                        | Type::AnyCompatibleRange
                        | Type::AnyMultiRange
                        | Type::AnyCompatibleMultiRange
                        | Type::AnyElement
                        | Type::AnyEnum => b'p',
                        Type::Base(_) | Type::Collated(_) => b'b',
                        Type::Enum(_) => b'e',
                        Type::Int4Range | Type::Range(_) => b'r',
                        Type::Int4MultiRange | Type::MultiRange(_) => b'm',
                        Type::RefCursor | Type::AclItem => b'b',
                        Type::Bool
                        | Type::RegtypeArray
                        | Type::AclArray
                        | Type::PgNodeTree
                        | Type::Json
                        | Type::Jsonb
                        | Type::Character(_)
                        | Type::Timetz(_)
                        | Type::TimeModified(_)
                        | Type::IntervalModified(_)
                        | Type::Scalar(_)
                        | Type::Bit(_)
                        | Type::Varbit(_)
                        | Type::Bytea
                        | Type::Date
                        | Type::Inet
                        | Type::Char
                        | Type::Name
                        | Type::Int2
                        | Type::Int4
                        | Type::Int8
                        | Type::Float4
                        | Type::Float8
                        | Type::Numeric
                        | Type::NumericModified { .. }
                        | Type::TsVector
                        | Type::TsQuery
                        | Type::Halfvec(_)
                        | Type::Vector(_)
                        | Type::Hstore(_)
                        | Type::TxidSnapshot
                        | Type::PgLsn
                        | Type::Uuid
                        | Type::Oid
                        | Type::Regproc
                        | Type::Regclass
                        | Type::Registered(_)
                        | Type::Regnamespace
                        | Type::Regtype
                        | Type::Text => b'b',
                        Type::Varchar(_)
                        | Type::Timestamp(_)
                        | Type::Timestamptz(_)
                        | Type::Array(_) => b'b',
                        Type::Unknown => unreachable!("unknown has no registered input function"),
                    };
                    let mut row = vec![
                        Value::Integer(ty.oid() as i64),
                        Value::Text(ty.name().into()),
                        Value::Integer(i64::from(match ty {
                            Type::Name => Type::Char.oid(),
                            Type::Scalar(scalar) => scalar.element_oid(),
                            Type::Array(element) => element.ty().oid(),
                            _ => 0,
                        })),
                        Value::Byte(match ty {
                            Type::Scalar(scalar)
                            | Type::Array(super::super::array::Element::Scalar(scalar)) => {
                                scalar.delimiter()
                            }
                            _ => b',',
                        }),
                        Value::Procedure(input as u32),
                        Value::Byte(kind),
                        Value::Integer(if let Type::Domain(d) = ty {
                            d.base().oid() as i64
                        } else {
                            0
                        }),
                        Value::Integer(collation(ty).into()),
                        Value::Integer(10),
                        Value::Integer(0),
                        Value::Null,
                        Value::Integer(if super::super::regtype::information_schema(ty) {
                            12423
                        } else {
                            11
                        }),
                        Value::Integer(ty.size().into()),
                        Value::Integer(builtin_array(ty).into()),
                    ];
                    type_metadata::append_builtin(&mut row, ty.oid() as u32);
                    row
                })
                .collect::<Vec<_>>();
            for ty in type_metadata::supplemental() {
                let mut row = vec![
                    Value::Integer(ty.oid.into()),
                    Value::Text(ty.name.into()),
                    Value::Integer(ty.element.into()),
                    Value::Byte(b','),
                    Value::Procedure(ty.input),
                    Value::Byte(ty.kind),
                    Value::Integer(0),
                    Value::Integer(ty.collation.into()),
                    Value::Integer(10),
                    Value::Integer(ty.relation.into()),
                    Value::Null,
                    Value::Integer(11),
                    Value::Integer(ty.length.into()),
                    Value::Integer(ty.array.into()),
                ];
                type_metadata::append_builtin(&mut row, ty.oid);
                rows.push(row);
            }
            rows.sort_unstable_by(|a, b| a[0].cmp(&b[0]));
            rows.into()
        },
    }
}

fn range_row(oid: u32, subtype: i32, collation: u32, diff: u32) -> Vec<Value> {
    // Default btree class OIDs from the pinned PostgreSQL bootstrap catalog.
    let class = match subtype {
        23 => 1978,
        20 => 3124,
        1082 => 3122,
        1114 => 3128,
        1184 => 3127,
        1700 => 3125,
        _ => unreachable!("built-in range subtype"),
    };
    let (canonical, multi) = match oid {
        3904 => (3914, 4451),
        3906 => (0, 4532),
        3908 => (0, 4533),
        3910 => (0, 4534),
        3912 => (3915, 4535),
        3926 => (3928, 4536),
        _ => unreachable!("built-in range type"),
    };
    range_metadata(oid, subtype, collation, diff, class, canonical, multi)
}

fn range_metadata(
    oid: u32,
    subtype: i32,
    collation: u32,
    diff: u32,
    class: i64,
    canonical: u32,
    multi: u32,
) -> Vec<Value> {
    vec![
        Value::Integer(oid.into()),
        Value::Integer(subtype.into()),
        Value::Integer(collation.into()),
        Value::Procedure(diff),
        Value::Integer(class),
        Value::Procedure(canonical),
        Value::Integer(multi.into()),
    ]
}

pub(super) fn with_ranges(registry: &super::super::enums::Registry) -> Table {
    use super::super::ranges::Definition;
    let mut ranges = table("pg_range").unwrap().clone();
    let mut rows = ranges.rows.to_vec();
    for (&oid, definition) in &registry.definitions {
        if let Some(range) = definition.range {
            let (class, collation, diff) = match range {
                Definition::Int4 | Definition::Int4Domain(_) => (1978, 0, 0),
                Definition::Int4Array => (10000, 0, 0),
                Definition::Int4Composite(_, _) => (10034, 0, 0),
                Definition::Varbit => (10043, 0, 0),
                Definition::Float8 => (3123, 0, 0),
                Definition::Float8Diff => (3123, 0, 219),
                Definition::TextC => (3126, C_COLLATION, 0),
                Definition::TextPatternC => (4217, C_COLLATION, 0),
                Definition::TextPattern => (4217, DEFAULT_COLLATION, 0),
            };
            rows.push(range_metadata(
                oid,
                range.subtype().oid(),
                collation,
                diff,
                class,
                0,
                definition.multirange_oid.unwrap_or(0),
            ));
        }
    }
    ranges.rows = rows.into();
    ranges
}
pub(super) fn with_enums(catalog: &super::Catalog) -> Table {
    let registry = catalog.enum_types();
    let mut table = type_catalog();
    let mut rows = table.rows.to_vec();
    let namespace = |schema: Option<&str>| {
        Value::Integer(
            schema
                .and_then(|s| catalog.namespaces.oid(s))
                .unwrap_or(2200)
                .into(),
        )
    };
    let mut add = |oid: u32, name: &str, input, kind| {
        let length = match kind {
            b'e' => 4,
            b'd' => registry.domain(oid).map_or(-1, |d| d.base().size()),
            b'b' => match registry.base.types.get(&oid) {
                Some(None) => 4,
                Some(Some(def)) => def.layout.size(),
                None => -1,
            },
            _ => -1,
        };
        let definition = match kind {
            b'm' => registry
                .definitions
                .values()
                .find(|d| d.multirange_oid == Some(oid)),
            b'r' => None,
            _ => registry.definitions.get(&oid),
        };
        let heap = registry
            .base
            .row_types
            .get(name)
            .filter(|(_, ty)| *ty == oid)
            .map(|(rel, _)| *rel);
        let array = if kind == b'r' {
            registry
                .definitions
                .get(&oid)
                .and_then(|d| d.range_array_oid)
        } else {
            definition.and_then(|d| d.array_oid)
        }
        .unwrap_or(0);
        let mut row = vec![
            Value::Integer(oid.into()),
            Value::Text(name.into()),
            Value::Integer(0),
            Value::Byte(b','),
            Value::Procedure(input),
            Value::Byte(kind),
            Value::Integer(registry.domain(oid).map_or(0, |d| d.base().oid().into())),
            Value::Integer(
                registry
                    .domain(oid)
                    .map_or(0, |d| collation(d.base()).into()),
            ),
            Value::Integer(
                catalog
                    .relation_owner(
                        registry
                            .multirange(oid)
                            .map_or(heap.unwrap_or(oid), |kind| kind.range().oid() as u32),
                    )
                    .into(),
            ),
            Value::Integer(
                registry
                    .definitions
                    .get(&oid)
                    .and_then(|d| d.relation)
                    .or(heap)
                    .unwrap_or(0)
                    .into(),
            ),
            if kind == b'r' {
                catalog.namespaces.acls.range_acl(oid)
            } else {
                Value::Null
            },
            namespace(definition.and_then(|d| d.array_schema().map(String::as_str))),
            Value::Integer(length.into()),
            Value::Integer(array.into()),
        ];
        if matches!(registry.base.types.get(&oid),Some(Some(d)) if d.layout==crate::sql::base::Layout::Int44)
        {
            row[2] = Value::Integer(23);
        }
        type_metadata::append_user(&mut row, registry, oid, kind);
        rows.push(row);
    };
    for (kind, name) in [
        (super::super::vector_catalog::Kind::Dense, "vector"),
        (super::super::vector_catalog::Kind::Half, "halfvec"),
    ] {
        if let (Some(oid), Some(input)) = (
            registry.vector.type_oid(kind),
            registry.vector.input_oid(kind),
        ) {
            add(oid, name, input, b'b');
        }
    }
    for (name, (_, ty)) in &registry.base.row_types {
        add(*ty, name, 2290, b'c');
    }
    for (&oid, definition) in &registry.definitions {
        if registry.base.composites.contains_key(&oid) {
            add(oid, &definition.name, 2290, b'c');
        } else if let Some(def) = registry.base.types.get(&oid) {
            add(
                oid,
                &definition.name,
                def.as_ref().map_or(2398, |d| d.input),
                b'b',
            )
        } else if definition.scalar_domain.is_some()
            || definition.varchar_domain
            || definition.text_domain
            || definition.int_array_domain
            || definition.enum_domain.is_some()
        {
            add(oid, &definition.name, 2597, b'd');
        } else if definition.range.is_some() {
            add(oid, &definition.name, 3834, b'r');
            if let Some(mid) = definition.multirange_oid {
                add(mid, &definition.companion_name(), 4231, b'm');
            }
        } else {
            add(oid, &definition.name, 3506, b'e');
        }
    }
    if let Some(hstore) = &registry.hstore {
        add(
            hstore.type_oid,
            "hstore",
            hstore.functions["hstore_in"],
            b'b',
        );
    }
    for (&oid, def) in &registry.definitions {
        for (array_oid, is_range) in def
            .array_oid
            .map(|id| (id, false))
            .into_iter()
            .chain(def.range_array_oid.map(|id| (id, true)))
        {
            let (array_name, element, schema) = if is_range {
                (def.range_array_name(), oid, None)
            } else {
                (
                    def.array_name(),
                    def.multirange_oid.unwrap_or(oid),
                    def.array_schema().map(String::as_str),
                )
            };
            let mut row = vec![
                Value::Integer(array_oid.into()),
                Value::Text(array_name),
                Value::Integer(element.into()),
                Value::Byte(b','),
                Value::Procedure(750),
                Value::Byte(b'b'),
                Value::Integer(0),
                Value::Integer(if def.text_domain || def.varchar_domain {
                    100
                } else {
                    0
                }),
                Value::Integer(catalog.relation_owner(oid).into()),
                Value::Integer(0),
                Value::Null,
                namespace(schema),
                Value::Integer(-1),
                Value::Integer(0),
            ];
            type_metadata::append_array(&mut row, registry, oid);
            rows.push(row);
        }
    }
    rows.sort_by(|a, b| a[0].cmp(&b[0]));
    table.rows = rows.into();
    table
}

pub(super) fn enum_labels(registry: &super::super::enums::Registry) -> Table {
    let mut rows = Vec::new();
    for (&oid, def) in &registry.definitions {
        for (i, (label, id)) in def.labels.iter().zip(&def.label_oids).enumerate() {
            rows.push(vec![
                Value::Integer((*id).into()),
                Value::Integer(oid.into()),
                Value::Float4(def.sort_order(i)),
                Value::Text(label.clone()),
            ]);
        }
    }
    super::column_catalogs::relation(
        "pg_enum",
        &[
            ("oid", Type::Oid),
            ("enumtypid", Type::Oid),
            ("enumsortorder", Type::Float4),
            ("enumlabel", Type::Name),
        ],
        rows,
    )
}

pub(super) fn extensions(registry: &super::super::enums::Registry) -> Table {
    Table {
        tablespace: None,
        heap: None,
        unlogged: false,
        autovacuum_disabled: false,
        options: None,
        estimated_rows: None,
        null_counts: None,
        attribute_stats: Vec::new(),
        primary_key: None,
        parents: Vec::new(),
        inherited_slots: Vec::new(),
        dropped_slots: Vec::new(),
        declared_local: Vec::new(),
        foreign_keys: Vec::new(),
        triggers: Vec::new(),
        rules: Vec::new(),
        unique_indexes: Vec::new(),
        ordered_indexes: Vec::new(),
        gist_indexes: Vec::new(),
        brin_indexes: Vec::new(),
        gin_indexes: Vec::new(),
        checks: Default::default(),
        not_null: Default::default(),
        constraint_oids: Default::default(),
        replica: None,
        not_null_format: Some(1),
        not_null_names: Some(Default::default()),
        defaults: Default::default(),
        columns: columns(
            "pg_extension",
            &[
                ("oid", Type::Oid),
                ("extname", Type::Name),
                ("extnamespace", Type::Oid),
                ("extversion", Type::Text),
                ("extowner", Type::Oid),
                ("extconfig", Type::Array(crate::sql::array::Element::Oid)),
            ],
        ),
        rows: registry
            .hstore
            .iter()
            .map(|h| {
                vec![
                    Value::Integer(i64::from(h.extension_oid)),
                    Value::Text("hstore".into()),
                    Value::Integer(2200),
                    Value::Text("1.8".into()),
                ]
            })
            .chain(registry.scalar_gin.iter().map(|t| {
                vec![
                    Value::Integer(i64::from(t.extension_oid)),
                    Value::Text("btree_gin".into()),
                    Value::Integer(2200),
                    Value::Text("1.3".into()),
                ]
            }))
            .chain(registry.pg_trgm.iter().map(|t| {
                vec![
                    Value::Integer(i64::from(t.extension_oid)),
                    Value::Text("pg_trgm".into()),
                    Value::Integer(2200),
                    Value::Text("1.6".into()),
                ]
            }))
            .chain(registry.unaccent.iter().map(|t| {
                vec![
                    Value::Integer(i64::from(t.extension_oid)),
                    Value::Text("unaccent".into()),
                    Value::Integer(2200),
                    Value::Text("1.1".into()),
                ]
            }))
            .chain(registry.vector.installation().into_iter().map(|v| {
                vec![
                    Value::Integer(i64::from(v.extension_oid)),
                    Value::Text("vector".into()),
                    Value::Integer(2200),
                    Value::Text("0.8.7".into()),
                ]
            }))
            .map(|mut row| {
                row.extend([Value::Integer(10), Value::Null]);
                row
            })
            .collect::<Vec<_>>()
            .into(),
    }
}

pub(super) fn descriptions(registry: &super::super::enums::Registry) -> Table {
    Table {
        tablespace: None,
        heap: None,
        unlogged: false,
        autovacuum_disabled: false,
        options: None,
        estimated_rows: None,
        null_counts: None,
        attribute_stats: Vec::new(),
        primary_key: None,
        parents: Vec::new(),
        inherited_slots: Vec::new(),
        dropped_slots: Vec::new(),
        declared_local: Vec::new(),
        foreign_keys: Vec::new(),
        triggers: Vec::new(),
        rules: Vec::new(),
        unique_indexes: Vec::new(),
        ordered_indexes: Vec::new(),
        gist_indexes: Vec::new(),
        brin_indexes: Vec::new(),
        gin_indexes: Vec::new(),
        checks: Default::default(),
        not_null: Default::default(),
        constraint_oids: Default::default(),
        replica: None,
        not_null_format: Some(1),
        not_null_names: Some(Default::default()),
        defaults: Default::default(),
        columns: columns(
            "pg_description",
            &[
                ("objoid", Type::Oid),
                ("classoid", Type::Oid),
                ("objsubid", Type::Int4),
                ("description", Type::Text),
            ],
        ),
        rows: registry
            .hstore
            .iter()
            .filter_map(|h| {
                h.comment.as_ref().map(|text| {
                    vec![
                        Value::Integer(i64::from(h.extension_oid)),
                        Value::Integer(3079),
                        Value::Integer(0),
                        Value::Text(text.clone()),
                    ]
                })
            })
            .chain(registry.scalar_gin.iter().filter_map(|t| {
                t.comment.as_ref().map(|text| {
                    vec![
                        Value::Integer(i64::from(t.extension_oid)),
                        Value::Integer(3079),
                        Value::Integer(0),
                        Value::Text(text.clone()),
                    ]
                })
            }))
            .chain(registry.pg_trgm.iter().filter_map(|t| {
                t.comment.as_ref().map(|text| {
                    vec![
                        Value::Integer(i64::from(t.extension_oid)),
                        Value::Integer(3079),
                        Value::Integer(0),
                        Value::Text(text.clone()),
                    ]
                })
            }))
            .chain(registry.unaccent.iter().filter_map(|t| {
                t.comment.as_ref().map(|text| {
                    vec![
                        Value::Integer(i64::from(t.extension_oid)),
                        Value::Integer(3079),
                        Value::Integer(0),
                        Value::Text(text.clone()),
                    ]
                })
            }))
            .chain(registry.vector.installation().into_iter().filter_map(|v| {
                v.comment.as_ref().map(|text| {
                    vec![
                        Value::Integer(i64::from(v.extension_oid)),
                        Value::Integer(3079),
                        Value::Integer(0),
                        Value::Text(text.clone()),
                    ]
                })
            }))
            .chain(descriptions::BUILTINS.iter().map(|&(class, object, text)| {
                vec![
                    Value::Integer(object),
                    Value::Integer(class),
                    Value::Integer(0),
                    Value::Text(text.into()),
                ]
            }))
            .collect::<Vec<_>>()
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_rows_have_distinct_executable_or_metadata_only_identities() {
        let types = table("pg_type").unwrap();
        assert_eq!(types.rows.len(), 205);
        assert_eq!(type_metadata::supplemental().len(), 62);
        let mut all = std::collections::BTreeSet::new();
        let mut seen = std::collections::BTreeSet::new();
        for row in &types.rows {
            let Value::Integer(oid) = row[0] else {
                panic!("invalid type OID")
            };
            let Value::Procedure(input_oid) = row[4] else {
                panic!("invalid input OID")
            };
            assert!(all.insert(oid));
            if let Some(extra) = type_metadata::identity(oid as u32) {
                assert_eq!(input_oid, extra.input);
                assert_eq!(row[1], Value::Text(extra.name.into()));
                assert!(super::super::super::functions::name_for_oid(input_oid).is_some());
                if extra.relation != 0 {
                    assert_eq!(
                        crate::sql::regclass::catalog_oid(extra.name),
                        Some(extra.relation)
                    );
                }
                continue;
            }
            assert!(seen.insert(oid));
            let (ty, _) = super::super::super::functions::input_functions()
                .find(|(ty, function)| *function as u32 == input_oid && ty.oid() as i64 == oid)
                .expect("catalog input must execute");
            assert_eq!(oid, ty.oid() as i64);
            assert_eq!(row[1], Value::Text(ty.name().into()));
            let delimiter = if matches!(oid, 603 | 1020) {
                b';'
            } else {
                b','
            };
            assert_eq!(row[3], Value::Byte(delimiter));
            assert_eq!(
                row[6],
                Value::Integer(match oid {
                    12437 => 23,
                    12440 | 12450 => 1043,
                    12442 => 19,
                    12448 => 1184,
                    _ => 0,
                })
            );
            let element = match oid {
                600 | 628 => 701,
                601 | 603 => 600,
                19 => 18,
                22 => 21,
                30 => 26,
                _ => {
                    if let Type::Array(element) = ty {
                        i64::from(element.ty().oid())
                    } else {
                        0
                    }
                }
            };
            assert_eq!(row[2], Value::Integer(element));
        }
        assert_eq!(
            seen,
            [
                16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 114, 142, 143, 199,
                271, 600, 601, 602, 603, 604, 628, 629, 650, 651, 700, 701, 718, 719, 774, 775,
                790, 791, 829, 869, 1000, 1001, 1002, 1003, 1005, 1006, 1007, 1009, 1010, 1011,
                1012, 1013, 1014, 1015, 1016, 1017, 1018, 1019, 1020, 1021, 1022, 1027, 1028, 1033,
                1040, 1041, 1042, 1043, 1082, 1083, 1114, 1115, 1182, 1183, 1184, 1185, 1186, 1187,
                1231, 1266, 1560, 1561, 1562, 1563, 1700, 1790, 2202, 2203, 2204, 2205, 2206, 2211,
                2275, 2276, 2277, 2283, 2950, 2951, 2970, 3220, 3221, 3500, 3614, 3615, 3643, 3645,
                3734, 3769, 3802, 3807, 3831, 3904, 3905, 3906, 3907, 3908, 3909, 3910, 3911, 3912,
                3913, 3926, 3927, 4072, 4073, 4089, 4096, 4191, 5038, 5039, 5069, 6150, 6151, 6157,
                12436, 12437, 12439, 12440, 12441, 12442, 12447, 12448, 12449, 12450
            ]
            .into_iter()
            .collect()
        );
        for row in &types.rows {
            if row[13] != Value::Integer(0) {
                assert!(types.rows.iter().any(|other| other[0] == row[13]
                    && other[2] == row[0]
                    && other[4] == Value::Procedure(750)));
            }
        }
        let name = types
            .rows
            .iter()
            .find(|row| row[0] == Value::Integer(19))
            .unwrap();
        assert_eq!(name[2], Value::Integer(18));
        let cstring = types
            .rows
            .iter()
            .find(|row| row[0] == Value::Integer(2275))
            .unwrap();
        assert_eq!(cstring[5], Value::Byte(b'p'));
        for (oid, name) in [(1033, "aclitem"), (1034, "_aclitem")] {
            let row = types
                .rows
                .iter()
                .find(|row| row[0] == Value::Integer(oid))
                .unwrap();
            assert_eq!(row[1], Value::Text(name.into()));
            assert_eq!(row[5], Value::Byte(b'b'));
        }
        assert_eq!(
            types
                .rows
                .iter()
                .filter(|row| row[5] == Value::Byte(b'b'))
                .count(),
            157
        );
        assert_eq!(
            types
                .rows
                .iter()
                .filter(|row| row[5] == Value::Byte(b'p'))
                .count(),
            26
        );
        for (oid, name) in [(269, "table_am_handler"), (325, "index_am_handler")] {
            let row = types
                .rows
                .iter()
                .find(|row| row[0] == Value::Integer(oid))
                .unwrap();
            assert_eq!(row[1], Value::Text(name.into()));
            assert_eq!(row[5], Value::Byte(b'p'));
        }
        let jsonb = types
            .rows
            .iter()
            .find(|row| row[0] == Value::Integer(3802))
            .unwrap();
        assert_eq!(jsonb[4], Value::Procedure(3806));
    }

    #[test]
    fn range_inventory_tracks_supported_types_and_builtins_are_distinct() {
        let ranges = table("pg_range").unwrap();
        assert_eq!(
            ranges.rows.as_ref(),
            &[
                range_row(3904, 23, 0, 3922),
                range_row(3906, 1700, 0, 3924),
                range_row(3908, 1114, 0, 3929),
                range_row(3910, 1184, 0, 3930),
                range_row(3912, 1082, 0, 3925),
                range_row(3926, 20, 0, 3923)
            ]
        );
        assert_eq!(ranges.columns.len(), 7);
        assert_eq!(ranges.columns[4].name, "rngsubopc");
        assert_eq!(ranges.columns[4].ty, Type::Oid);
        assert!(
            ranges.columns[..3]
                .iter()
                .all(|column| column.ty == Type::Oid)
        );
        assert!(is_reserved("pg_type"));
        assert!(is_reserved("pg_range"));
        assert!(!is_reserved("PG_TYPE"));
        assert!(table("unimplemented_catalog").is_none());
        assert!(std::ptr::eq(
            table("pg_type").unwrap(),
            table("pg_type").unwrap()
        ));
    }
}
