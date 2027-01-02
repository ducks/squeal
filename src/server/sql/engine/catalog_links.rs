//! Pinned metadata and snapshot projections used by catalog joins.
use super::*;
use crate::sql::{
    array::{self, Element},
    discovery::Kind,
};
use std::sync::LazyLock;

type Descriptors = (Vec<(String, i32)>, Vec<Vec<Option<String>>>);

fn field(name: &str, oid: i32) -> Type {
    use Type::*;
    match (name, oid) {
        (
            "prosupport" | "prsstart" | "prstoken" | "prsend" | "prsheadline" | "prslextype"
            | "tmplinit" | "tmpllexize" | "trffromsql" | "trftosql",
            26,
        ) => Regproc,
        ("prosqlbody", 25) => PgNodeTree,
        (_, 16) => Bool,
        (_, 18) => Char,
        (_, 19) => Name,
        (_, 21) => Int2,
        (_, 23) => Int4,
        (_, 25) => Text,
        (_, 26) => Oid,
        (_, 30) => Scalar(Kind::OidVector),
        (_, 194) => PgNodeTree,
        (_, 700) => Float4,
        (_, 1002) => Array(Element::Char),
        (_, 1009) => Array(Element::Text),
        (_, 1028) => Array(Element::Oid),
        _ => unreachable!("invalid bootstrap field {name} {oid}"),
    }
}

fn value(text: Option<String>, ty: Type) -> Value {
    let Some(s) = text else {
        return Value::Null;
    };
    match ty {
        Type::Regproc => Value::Procedure(s.parse().unwrap()),
        Type::Bool => Value::Bool(s == "t"),
        Type::Char => Value::Byte(s.as_bytes()[0]),
        Type::Oid | Type::Int2 | Type::Int4 => Value::Integer(s.parse().unwrap()),
        Type::Name | Type::Text | Type::PgNodeTree => Value::Text(s),
        Type::Scalar(kind) => Value::Scalar(kind, s),
        Type::Float4 => Value::Float4(crate::sql::float4::Float4::new(s.parse().unwrap())),
        Type::Array(el) => Value::Array(Box::new(
            array::input(&s, el, false, EvaluationContext::default()).expect("bootstrap array"),
        )),
        _ => unreachable!(),
    }
}

static BOOTSTRAP: LazyLock<BTreeMap<String, Table>> = LazyLock::new(|| {
    let raw: BTreeMap<String, Descriptors> =
        serde_json::from_str(include_str!("catalog_links/bootstrap.json"))
            .expect("pinned catalog descriptors");
    raw.into_iter()
        .map(|(name, (cols, data))| {
            let fields = cols
                .iter()
                .map(|(n, id)| (n.as_str(), field(n, *id)))
                .collect::<Vec<_>>();
            let rows = data
                .into_iter()
                .map(|row| {
                    assert_eq!(row.len(), fields.len());
                    row.into_iter()
                        .zip(&fields)
                        .map(|(s, (_, ty))| value(s, *ty))
                        .collect()
                })
                .collect();
            let table = column_catalogs::relation(&name, &fields, rows);
            (name, table)
        })
        .collect()
});
pub(super) fn bootstrap(name: &str) -> &'static Table {
    &BOOTSTRAP[name]
}

pub(in crate::sql) fn procedure_oid(name: &str, args: &str) -> Option<u32> {
    bootstrap("pg_proc").rows.iter().find_map(|row| {
        let (Value::Integer(id), Value::Text(label), Value::Scalar(Kind::OidVector, signature)) =
            (&row[0], &row[1], &row[13])
        else {
            return None;
        };
        (label == name && signature == args).then_some(*id as u32)
    })
}
pub(in crate::sql) fn procedure_name(oid: u32) -> Option<&'static str> {
    static NAMES: LazyLock<BTreeMap<u32, &'static str>> = LazyLock::new(|| {
        bootstrap("pg_proc")
            .rows
            .iter()
            .map(|row| {
                let (Value::Integer(id), Value::Text(name)) = (&row[0], &row[1]) else {
                    unreachable!()
                };
                (*id as u32, name.as_str())
            })
            .collect()
    });
    NAMES.get(&oid).copied()
}

pub(super) fn fixed(name: &str) -> Option<&'static Table> {
    match name {
        "pg_authid" | "pg_proc" | "pg_auth_members" | "pg_shdescription" => None,
        _ if name.starts_with("pg_") => BOOTSTRAP.get(name),
        _ => None,
    }
}

pub(super) const DYNAMIC: &[&str] = &[
    "pg_ts_dict",
    "pg_ts_config",
    "pg_ts_config_map",
    "pg_sequence",
    "pg_partitioned_table",
    "pg_trigger",
    "pg_auth_members",
    "pg_default_acl",
    "pg_db_role_setting",
    "pg_shdescription",
    "pg_foreign_data_wrapper",
    "pg_foreign_server",
    "pg_foreign_table",
];

pub(super) fn table(c: &Catalog, name: &str) -> Result<Table> {
    use Type::*;
    use Value::{Bool as B, Integer as I};
    match name {
        "pg_ts_dict" => Ok(c.search.dictionaries.table()),
        "pg_ts_config" | "pg_ts_config_map" => Ok(c.search.table(name)),
        "pg_sequence" => Ok(column_catalogs::relation(
            name,
            &[
                ("seqrelid", Oid),
                ("seqtypid", Oid),
                ("seqstart", Int8),
                ("seqincrement", Int8),
                ("seqmax", Int8),
                ("seqmin", Int8),
                ("seqcache", Int8),
                ("seqcycle", Bool),
            ],
            c.sequences
                .iter()
                .map(|(n, d)| {
                    let o = d.options();
                    vec![
                        I(c.relation_oids[n].into()),
                        I(o.ty.unwrap().oid().into()),
                        I(o.start.unwrap()),
                        I(o.increment.unwrap()),
                        I(o.max.flatten().unwrap()),
                        I(o.min.flatten().unwrap()),
                        I(o.cache.unwrap()),
                        B(o.cycle.unwrap()),
                    ]
                })
                .collect(),
        )),
        "pg_partitioned_table" => partitions(c),
        "pg_trigger" => triggers::catalog(c),
        "pg_foreign_data_wrapper" | "pg_foreign_server" | "pg_foreign_table" => {
            Ok(c.foreign.table(c, name))
        }
        _ => c.namespaces.acls.catalog(name),
    }
}

fn vector(ty: Kind, items: &[u32]) -> Value {
    Value::Scalar(
        ty,
        items
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

fn partitions(c: &Catalog) -> Result<Table> {
    use Type::*;
    let mut rows = vec![];
    for (name, keys) in &c.range_keys {
        let table = &c.tables[name];
        let hash = c.partitions.roots.get(name);
        let strategy = if hash.is_some() {
            b'h'
        } else if c.partitions.lists.contains(name) {
            b'l'
        } else {
            b'r'
        };
        let mut attrs = vec![];
        let mut classes = vec![];
        let mut collations = vec![];
        for (i, key) in keys.iter().enumerate() {
            if c.partitions.row_keys.contains_key(name) {
                attrs.push(0);
                classes.push(10034);
                collations.push(0);
                break;
            }
            let (j, col) = table
                .columns
                .iter()
                .enumerate()
                .find(|(_, col)| &col.name == key)
                .ok_or_else(|| limit("invalid partition key"))?;
            let expr = c.partitions.divisors.contains_key(name)
                || c.partitions.text_keys.get(name) == Some(&true)
                || c.partitions
                    .range_offsets
                    .get(name)
                    .is_some_and(|m| m.contains_key(&i));
            attrs.push(if expr { 0 } else { 1 + j as u32 });
            use super::partition_order::Order;
            let order = c.partitions.order(name, i);
            let class = if order == Some(Order::Oid) {
                Some(1981)
            } else if let Some(keys) = hash {
                if let Some(proc) = keys[i].1 {
                    c.hash_class_for(proc, col.ty)
                } else {
                    operator_data::CLASSES.iter().find_map(
                        |&(_, default, [id, method, _, input, _])| {
                            (default
                                && method == 405
                                && input
                                    == if matches!(col.ty, Type::Varchar(_)) {
                                        25
                                    } else {
                                        col.ty.oid() as u32
                                    })
                            .then_some(id)
                        },
                    )
                }
            } else {
                if col.ty == Type::Scalar(Kind::Money) {
                    Some(10047)
                } else {
                    btree_class::class_oid(col.ty.oid(), None).map(|v| v as u32)
                }
            };
            classes.push(
                class.ok_or_else(|| {
                    SqlError::new("0A000", "unsupported partition operator class")
                })?,
            );
            collations.push(match order {
                Some(Order::C) => 950,
                Some(Order::Posix) => 951,
                _ => system_catalogs::collation(col.ty),
            });
        }
        let default = c.default_child(name).map_or(0, |n| c.relation_oids[n]);
        rows.push(vec![
            Value::Integer(c.relation_oids[name].into()),
            Value::Byte(strategy),
            Value::Integer(attrs.len() as i64),
            Value::Integer(default.into()),
            vector(Kind::Int2Vector, &attrs),
            vector(Kind::OidVector, &classes),
            vector(Kind::OidVector, &collations),
        ]);
    }
    Ok(column_catalogs::relation(
        "pg_partitioned_table",
        &[
            ("partrelid", Oid),
            ("partstrat", Char),
            ("partnatts", Int2),
            ("partdefid", Oid),
            ("partattrs", Scalar(Kind::Int2Vector)),
            ("partclass", Scalar(Kind::OidVector)),
            ("partcollation", Scalar(Kind::OidVector)),
        ],
        rows,
    ))
}
