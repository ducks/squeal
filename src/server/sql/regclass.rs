use super::parser::{Expr, ExprKind, Item, Select, Source};
use super::types::*;
use std::collections::BTreeMap;

pub(crate) type Attribute = (
    i64,
    &'static str,
    i64,
    i64,
    i64,
    i64,
    i64,
    bool,
    bool,
    i64,
    u8,
    bool,
    u8,
);
pub(crate) struct Primary {
    pub rel: u32,
    pub table: &'static str,
    pub index: u32,
    pub name: &'static str,
    pub oid: u32,
    pub key: &'static [usize],
}
#[path = "engine/bootstrap_data.rs"]
pub(crate) mod bootstrap;

pub(super) const NUMA_VIEW: &str = "pg_shmem_allocations_numa";
pub(super) const CATALOGS: &[(&str, u32)] = &[
    (NUMA_VIEW, 12138),
    ("pg_stats", 12053),
    ("pg_indexes", 12043),
    ("pg_roles", 12000),
    ("pg_available_extensions", 12081),
    ("pg_available_extension_versions", 12085),
    ("pg_config", 12130),
    ("pg_timezone_names", 12126),
    ("pg_timezone_abbrevs", 12122),
    ("pg_stat_progress_copy", 12333),
    ("pg_stat_slru", 12236),
    ("pg_stat_wal", 12305),
    ("pg_settings", 12104),
    ("pg_wait_events", 12351),
    ("pg_backend_memory_contexts", 12142),
    ("pg_file_settings", 12110),
    ("pg_hba_file_rules", 12114),
    ("pg_ident_file_mappings", 12118),
    ("pg_prepared_xacts", 12090),
    ("pg_stat_wal_receiver", 12240),
    ("pg_policy", 3256),
    ("pg_statistic", 2619),
    ("pg_statistic_ext", 3381),
    ("pg_tablespace", 1213),
    ("pg_type", 1247),
    ("pg_enum", 3501),
    ("pg_proc", 1255),
    ("pg_aggregate", 2600),
    ("pg_conversion", 2607),
    ("pg_init_privs", 3394),
    ("pg_cast", 2605),
    ("pg_depend", 2608),
    ("pg_shdepend", 1214),
    ("pg_largeobject", 2613),
    ("pg_largeobject_metadata", 2995),
    ("pg_replication_origin", 6000),
    ("pg_authid", 1260),
    ("pg_attribute", 1249),
    ("pg_am", 2601),
    ("pg_amop", 2602),
    ("pg_operator", 2617),
    ("pg_amproc", 2603),
    ("pg_opclass", 2616),
    ("pg_opfamily", 2753),
    ("pg_attrdef", 2604),
    ("pg_class", 1259),
    ("pg_index", 2610),
    ("pg_constraint", 2606),
    ("pg_database", 1262),
    ("pg_event_trigger", 3466),
    ("pg_inherits", 2611),
    ("pg_description", 2609),
    ("pg_rewrite", 2618),
    ("pg_namespace", 2615),
    ("pg_extension", 3079),
    ("pg_collation", 3456),
    ("pg_range", 3541),
    ("pg_publication", 6104),
    ("pg_publication_namespace", 6237),
    ("pg_publication_rel", 6106),
    ("pg_auth_members", 1261),
    ("pg_foreign_server", 1417),
    ("pg_user_mapping", 1418),
    ("pg_sequence", 2224),
    ("pg_foreign_data_wrapper", 2328),
    ("pg_shdescription", 2396),
    ("pg_language", 2612),
    ("pg_trigger", 2620),
    ("pg_db_role_setting", 2964),
    ("pg_foreign_table", 3118),
    ("pg_partitioned_table", 3350),
    ("pg_statistic_ext_data", 3429),
    ("pg_transform", 3576),
    ("pg_shseclabel", 3592),
    ("pg_seclabel", 3596),
    ("pg_ts_dict", 3600),
    ("pg_ts_parser", 3601),
    ("pg_ts_config", 3602),
    ("pg_ts_config_map", 3603),
    ("pg_ts_template", 3764),
    ("pg_subscription", 6100),
    ("pg_subscription_rel", 6102),
    ("pg_default_acl", 826),
];

// Catalog, primary index name and index OID from the pinned PostgreSQL 18 catalogs.
pub(super) const OID_INDEXES: &[(&str, &str, u32)] = &[
    (
        "pg_largeobject_metadata",
        "pg_largeobject_metadata_oid_index",
        2996,
    ),
    ("pg_database", "pg_database_oid_index", 2672),
    ("pg_default_acl", "pg_default_acl_oid_index", 828),
    ("pg_auth_members", "pg_auth_members_oid_index", 6303),
    ("pg_foreign_server", "pg_foreign_server_oid_index", 113),
    ("pg_user_mapping", "pg_user_mapping_oid_index", 174),
    (
        "pg_foreign_data_wrapper",
        "pg_foreign_data_wrapper_oid_index",
        112,
    ),
    ("pg_language", "pg_language_oid_index", 2682),
    ("pg_trigger", "pg_trigger_oid_index", 2702),
    ("pg_transform", "pg_transform_oid_index", 3574),
    ("pg_ts_dict", "pg_ts_dict_oid_index", 3605),
    ("pg_ts_parser", "pg_ts_parser_oid_index", 3607),
    ("pg_ts_config", "pg_ts_config_oid_index", 3712),
    ("pg_ts_template", "pg_ts_template_oid_index", 3767),
    ("pg_subscription", "pg_subscription_oid_index", 6114),
    ("pg_policy", "pg_policy_oid_index", 3257),
    ("pg_statistic_ext", "pg_statistic_ext_oid_index", 3380),
    ("pg_tablespace", "pg_tablespace_oid_index", 2697),
    ("pg_type", "pg_type_oid_index", 2703),
    ("pg_enum", "pg_enum_oid_index", 3502),
    ("pg_constraint", "pg_constraint_oid_index", 2667),
    ("pg_event_trigger", "pg_event_trigger_oid_index", 3468),
    ("pg_proc", "pg_proc_oid_index", 2690),
    ("pg_rewrite", "pg_rewrite_oid_index", 2692),
    ("pg_cast", "pg_cast_oid_index", 2660),
    ("pg_conversion", "pg_conversion_oid_index", 2670),
    ("pg_class", "pg_class_oid_index", 2662),
    ("pg_authid", "pg_authid_oid_index", 2677),
    ("pg_am", "pg_am_oid_index", 2652),
    ("pg_amop", "pg_amop_oid_index", 2756),
    ("pg_operator", "pg_operator_oid_index", 2688),
    ("pg_amproc", "pg_amproc_oid_index", 2757),
    ("pg_attrdef", "pg_attrdef_oid_index", 2657),
    ("pg_namespace", "pg_namespace_oid_index", 2685),
    ("pg_opclass", "pg_opclass_oid_index", 2687),
    ("pg_opfamily", "pg_opfamily_oid_index", 2755),
    ("pg_extension", "pg_extension_oid_index", 3080),
    ("pg_collation", "pg_collation_oid_index", 3085),
    ("pg_publication", "pg_publication_oid_index", 6110),
    (
        "pg_publication_namespace",
        "pg_publication_namespace_oid_index",
        6238,
    ),
    ("pg_publication_rel", "pg_publication_rel_oid_index", 6112),
];

pub(super) fn oid_index(name: &str) -> Option<(&'static str, u32)> {
    OID_INDEXES
        .iter()
        .find_map(|&(table, index, id)| (table == name).then_some((index, id)))
}

pub(super) fn catalog_oid(name: &str) -> Option<u32> {
    CATALOGS
        .iter()
        .find_map(|&(n, oid)| (name == n).then_some(oid))
        .or_else(|| {
            bootstrap::PRIMARY
                .iter()
                .find_map(|p| (p.name == name).then_some(p.index))
        })
}

pub(super) fn catalog_name(oid: u32) -> Option<&'static str> {
    CATALOGS
        .iter()
        .find_map(|&(name, id)| (oid == id).then_some(name))
        .or_else(|| {
            bootstrap::PRIMARY
                .iter()
                .find_map(|p| (p.index == oid).then_some(p.name))
        })
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Storage {
    pub(crate) bytes: Option<usize>,
    pub(crate) node: u32,
    pub(crate) space: u32,
}
pub(crate) type StorageMap = std::sync::Arc<BTreeMap<u32, Storage>>;

#[derive(Clone, Debug, Default)]
pub struct RelationNames {
    pub(crate) access_methods: std::sync::Arc<BTreeMap<u32, String>>,
    pub(crate) output_path: Option<String>,
    pub(crate) statistics_columns: BTreeMap<u32, String>,
    pub(crate) constraint_owners: std::sync::Arc<BTreeMap<u32, (String, u32)>>,
    pub(crate) materialized_views: std::sync::Arc<std::collections::BTreeSet<u32>>,
    pub(crate) table_columns: std::sync::Arc<BTreeMap<u32, BTreeMap<usize, String>>>,
    pub(crate) partition_constraints:
        std::sync::Arc<super::engine::partition_constraint::Definitions>,
    pub(crate) partition_keys: BTreeMap<u32, String>,
    pub(crate) partition_roots: BTreeMap<u32, u32>,
    pub(crate) hash_class_validity: BTreeMap<u32, bool>,
    pub(crate) hash_keys: BTreeMap<u32, Vec<(super::Type, Option<u32>)>>,
    pub(crate) publishable: std::sync::Arc<std::collections::BTreeSet<u32>>,
    pub(crate) sizes: StorageMap,
    pub(crate) temporary: BTreeMap<String, u32>,
    pub(crate) restricted: BTreeMap<u32, std::collections::BTreeSet<u32>>,
    pub(crate) role_comments: BTreeMap<u32, String>,
    pub(crate) role_oids: BTreeMap<String, u32>,
    pub(crate) schema_oids: BTreeMap<String, u32>,
    pub(crate) schema_grants: BTreeMap<String, u8>,
    pub(crate) type_schema_usage: BTreeMap<String, std::collections::BTreeSet<u32>>,
    pub(crate) indexes: std::sync::Arc<IndexDefinitions>,
    pub(crate) temporary_indexes: Option<std::sync::Arc<IndexDefinitions>>,
    pub(crate) comments: BTreeMap<u32, BTreeMap<u32, String>>,
    pub(crate) names: BTreeMap<String, u32>,
    pub(crate) enums: super::enums::Registry,
    pub(crate) routines: super::routines::Registry,
}

#[derive(Debug, Default)]
pub(crate) struct IndexDefinitions {
    pub entries: BTreeMap<u32, IndexDefinition>,
    pub constraints: BTreeMap<u32, Result<IndexKey>>,
    pub bytes: usize,
}
#[derive(Debug)]
pub(crate) struct IndexDefinition {
    pub properties: super::index_properties::Properties,
    pub public_offset: Option<usize>,
    pub pretty_suffix: Option<(usize, String)>,
    pub sql: String,
    pub columns: Vec<IndexKey>,
}

#[derive(Debug, Clone)]
pub(crate) struct IndexKey {
    pub sql: String,
    pub pretty: Option<String>,
}

impl IndexDefinitions {
    pub(super) fn get(&self, oid: u32) -> Option<&IndexDefinition> {
        // Bootstrap definitions never change and are shared by all portal snapshots.
        static BUILTINS: std::sync::OnceLock<BTreeMap<u32, IndexDefinition>> =
            std::sync::OnceLock::new();
        self.entries.get(&oid).or_else(|| {
            BUILTINS
                .get_or_init(|| {
                    bootstrap::PRIMARY
                        .iter()
                        .map(|p| {
                            let cols: Vec<_> = p
                                .key
                                .iter()
                                .map(|&num| {
                                    bootstrap::ATTRIBUTES
                                        .iter()
                                        .find(|a| a.0 == i64::from(p.rel) && a.4 == num as i64)
                                        .expect("bootstrap key column")
                                        .1
                                })
                                .collect();
                            let sql = format!(
                                "CREATE UNIQUE INDEX {} ON pg_catalog.{} USING btree ({})",
                                p.name,
                                p.table,
                                cols.join(", ")
                            );
                            (
                                p.index,
                                IndexDefinition {
                                    properties: super::index_properties::Properties {
                                        method: "btree",
                                        keys: cols.len(),
                                        ..Default::default()
                                    },
                                    pretty_suffix: None,
                                    public_offset: None,
                                    sql,
                                    columns: cols
                                        .into_iter()
                                        .map(|c| c.to_owned().into())
                                        .collect(),
                                },
                            )
                        })
                        .collect()
                })
                .get(&oid)
        })
    }
}

impl From<String> for IndexKey {
    fn from(sql: String) -> Self {
        Self { sql, pretty: None }
    }
}

impl RelationNames {
    pub(crate) fn bytes(&self) -> usize {
        self.names
            .keys()
            .map(|name| name.len() + 160)
            .sum::<usize>()
            + self
                .comments
                .values()
                .map(|entries| 256 + entries.values().map(|text| 512 + text.len()).sum::<usize>())
                .sum::<usize>()
            + self
                .schema_oids
                .keys()
                .chain(self.role_oids.keys())
                .map(|n| n.len() + 128)
                .sum::<usize>()
            + self
                .restricted
                .values()
                .map(|roles| 128 + 64 * roles.len())
                .sum::<usize>()
            + self
                .role_comments
                .values()
                .map(|s| s.len() + 80)
                .sum::<usize>()
            + self.partition_roots.len() * 32
            + self
                .partition_keys
                .values()
                .map(|v| v.len() + 64)
                .sum::<usize>()
            + self.publishable.len() * 32
            + self.sizes.len() * 64
            + self.indexes.bytes
            + self.temporary_indexes.as_ref().map_or(0, |idx| idx.bytes)
            + self.enums.bytes()
            + self.routines.bytes()
    }
}

#[cfg(test)]
fn input(value: &str, relations: Option<&RelationNames>) -> Result<u32> {
    input_with_path(value, relations, super::SearchPath::default())
}

pub fn input_with_path(
    value: &str,
    relations: Option<&RelationNames>,
    path: super::SearchPath,
) -> Result<u32> {
    if value == "-" {
        return Ok(0);
    }
    if !value.is_empty() && value.bytes().all(|c| c.is_ascii_digit()) {
        return super::oid::parse(value);
    }
    let mut parts = super::regproc::identifiers(value)?;
    if parts.len() > 3 {
        return Err(SqlError::new(
            "42601",
            "improper qualified name (too many dotted names)",
        ));
    }
    if parts.len() == 3 {
        return Err(SqlError::new(
            "0A000",
            "database-qualified regclass names are not supported",
        ));
    }
    let relation = parts
        .pop()
        .ok_or_else(|| SqlError::new("42602", "invalid name syntax"))?;
    let name = super::relation::RelationName::new(parts.pop(), relation);
    if name.catalog_visible() {
        if let Some(oid) = catalog_oid(&name.name) {
            return Ok(oid);
        }
    }
    let Some(relations) = relations else {
        return Err(SqlError::new(
            "0A000",
            "relation names require an explicit catalog-bound regclass cast",
        ));
    };
    if matches!(name.schema.as_deref(), None | Some("pg_temp")) {
        if let Some(&oid) = relations.temporary.get(&name.name) {
            return Ok(oid);
        }
    }
    if let Some(id) = name
        .schema
        .as_ref()
        .and_then(|s| relations.schema_oids.get(s))
    {
        if let Some(oid) = relations.names.get(&format!("\u{1f}{id:x}:{}", name.name)) {
            return Ok(*oid);
        }
    }
    if path.public_visible(name.schema.as_deref()) {
        if let Some(oid) = relations.names.get(&name.name) {
            return Ok(*oid);
        }
    }
    Err(SqlError::new(
        "42P01",
        format!("relation \"{name}\" does not exist"),
    ))
}

pub(super) fn quote(name: &str) -> String {
    let simple = name
        .bytes()
        .enumerate()
        .all(|(i, c)| c == b'_' || c.is_ascii_lowercase() || (i > 0 && c.is_ascii_digit()));
    if !name.is_empty() && simple && !super::keywords::QUOTED.contains(&name) {
        name.into()
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

#[cfg(test)]
fn output(oid: u32, relations: Option<&RelationNames>) -> String {
    output_with_path(oid, relations, super::SearchPath::default())
}

pub(super) fn publishable(oid: u32, context: EvaluationContext) -> Value {
    if catalog_name(oid).is_some() {
        return Value::Bool(false);
    }
    let Some(r) = context.relations else {
        return Value::Null;
    };
    if r.publishable.contains(&oid) {
        Value::Bool(true)
    } else if r
        .names
        .values()
        .chain(r.temporary.values())
        .any(|id| *id == oid)
    {
        Value::Bool(false)
    } else {
        Value::Null
    }
}

// Resolve an existing name in the active path, including a scoped relation
// that masks a public relation with the same unqualified identifier.
fn visible_id(name: &str, context: EvaluationContext) -> Option<u32> {
    let relations = context.relations?;
    if let Some(oid) = relations.temporary.get(name) {
        return Some(*oid);
    }
    if let Some(oid) = catalog_oid(name) {
        return Some(oid);
    }
    let context = EvaluationContext {
        path_text: context.path_text.or(relations.output_path.as_deref()),
        ..context
    };
    super::functions::explicit_schemas(context)
        .into_iter()
        .find_map(|schema| {
            if schema == "public"
                && let Some(oid) = relations.names.get(name)
            {
                return Some(*oid);
            }
            let id = relations.schema_oids.get(schema)?;
            relations
                .names
                .get(&format!("\u{1f}{id:x}:{name}"))
                .copied()
        })
}

pub(super) fn visible(oid: u32, context: EvaluationContext) -> Value {
    if catalog_name(oid).is_some() {
        return Value::Bool(true);
    }
    context
        .relations
        .and_then(|r| {
            r.names
                .iter()
                .chain(&r.temporary)
                .find(|(_, id)| **id == oid)
        })
        .map_or(Value::Null, |(key, _)| {
            Value::Bool(visible_id(super::relation::unqualified(key), context) == Some(oid))
        })
}

pub(super) fn output_with_context(oid: u32, context: EvaluationContext) -> String {
    if let Some((key, _)) = context
        .relations
        .and_then(|r| r.names.iter().find(|(_, id)| **id == oid))
    {
        let name = super::relation::unqualified(key);
        if visible_id(name, context) == Some(oid) {
            return quote(name);
        }
        if name == key {
            return format!("public.{}", quote(name));
        }
    }
    output_with_path(oid, context.relations, context.search_path)
}

pub fn output_with_path(
    oid: u32,
    relations: Option<&RelationNames>,
    path: super::SearchPath,
) -> String {
    if oid == 0 {
        return "-".into();
    }
    if let Some(name) = catalog_name(oid) {
        return name.into();
    }
    if let Some((name, _)) = relations.and_then(|r| r.temporary.iter().find(|(_, id)| **id == oid))
    {
        return quote(name);
    }
    relations
        .and_then(|relations| relations.names.iter().find(|(_, id)| **id == oid))
        .map_or_else(
            || oid.to_string(),
            |(name, _)| {
                if let Some((oid, relation)) =
                    name.strip_prefix('\u{1f}').and_then(|s| s.split_once(':'))
                {
                    if let Some((schema, _)) = relations.and_then(|r| {
                        r.schema_oids
                            .iter()
                            .find(|(_, id)| u32::from_str_radix(oid, 16).ok() == Some(**id))
                    }) {
                        return format!("{}.{}", quote(schema), quote(relation));
                    }
                }
                let name = quote(name);
                if path == super::SearchPath::Empty {
                    format!("public.{name}")
                } else {
                    name
                }
            },
        )
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    if source == target
        || matches!(
            (source, target),
            (
                Type::Unknown
                    | Type::Text
                    | Type::Name
                    | Type::Oid
                    | Type::Int2
                    | Type::Int4
                    | Type::Int8,
                Type::Regclass
            ) | (
                Type::Regclass,
                Type::Text | Type::Name | Type::Oid | Type::Int4 | Type::Int8
            )
        )
    {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!(
            "cannot cast type {} to {}",
            source.display_name(),
            target.display_name()
        ),
    ))
}

pub fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    let target_base = target.string_cast_type();
    validate_cast(source.string_cast_type(), target_base)?;
    if value == Value::Null {
        return Ok(Value::Null);
    }
    if source == target {
        return Ok(value);
    }
    match (value, target_base) {
        (Value::Text(value), Type::Regclass) => Ok(Value::Relation(input_with_path(
            &value,
            context.relations,
            context.search_path,
        )?)),
        (Value::Integer(value), Type::Regclass) => Ok(Value::Relation(
            if matches!(source, Type::Int2 | Type::Int4) {
                value as u32
            } else {
                u32::try_from(value).map_err(|_| SqlError::new("22003", "OID out of range"))?
            },
        )),
        (Value::Relation(value), Type::Int4) => Ok(Value::Integer(value as i32 as i64)),
        (Value::Relation(value), Type::Oid | Type::Int8) => Ok(Value::Integer(i64::from(value))),
        (Value::Relation(value), Type::Text | Type::Name) => {
            let text = Value::Text(output_with_context(value, context));
            super::types::cast_context(text, Type::Text, target, explicit, context)
        }
        _ => Err(SqlError::new("XX000", "invalid regclass cast value")),
    }
}

pub(super) fn resolve_expr_collect(
    expr: &mut Expr,
    relations: &RelationNames,
    targets: &mut Vec<u32>,
    path: super::SearchPath,
) -> Result<()> {
    match &mut expr.kind {
        ExprKind::Cast(inner, target, _, _) => {
            resolve_expr_collect(inner, relations, targets, path)?;
            if *target == Type::Regclass {
                if let ExprKind::Literal(value, Type::Unknown) = &inner.kind {
                    let value = cast(
                        value.clone(),
                        Type::Unknown,
                        Type::Regclass,
                        true,
                        EvaluationContext {
                            search_path: path,
                            ..Default::default()
                        }
                        .with_relations(relations),
                    )
                    .map_err(|error| error.at(inner.position))?;
                    if let (ExprKind::Literal(Value::Text(text), _), Value::Relation(oid)) =
                        (&inner.kind, &value)
                    {
                        if text != "-" && !text.bytes().all(|c| c.is_ascii_digit()) {
                            targets.push(*oid);
                        }
                    }
                    inner.kind = ExprKind::Literal(value, Type::Regclass);
                }
            }
        }
        ExprKind::ExtractEpoch(inner)
        | ExprKind::Field(inner, _)
        | ExprKind::BitNot(inner)
        | ExprKind::UnaryPlus(inner)
        | ExprKind::UnaryMinus(inner)
        | ExprKind::Not(inner)
        | ExprKind::Is(inner, ..) => resolve_expr_collect(inner, relations, targets, path)?,
        ExprKind::Binary(_, left, right) | ExprKind::ScalarArray(_, left, right, _) => {
            resolve_expr_collect(left, relations, targets, path)?;
            resolve_expr_collect(right, relations, targets, path)?;
        }
        ExprKind::Call(name, args)
            if matches!(
                name.as_str(),
                "pg_relation_size"
                    | "pg_relation_filenode"
                    | "pg_relation_is_publishable"
                    | "pg_partition_root"
                    | "pg_get_partkeydef"
            ) && args.len() == 1
                || name == "pg_relation_size" && args.len() == 2 =>
        {
            let arg = &mut args[0];
            if matches!(arg.kind, ExprKind::Literal(Value::Text(_), Type::Unknown)) {
                arg.kind = ExprKind::Cast(Box::new(arg.clone()), Type::Regclass, None, None);
            }
            for arg in args {
                resolve_expr_collect(arg, relations, targets, path)?;
            }
        }
        ExprKind::Call(name, args)
            if super::xml_mapping::resolve(name) == Some(super::xml_mapping::Operation::Table)
                && args.len() == 4 =>
        {
            let arg = &mut args[0];
            if matches!(arg.kind, ExprKind::Literal(Value::Text(_), Type::Unknown)) {
                arg.kind = ExprKind::Cast(Box::new(arg.clone()), Type::Regclass, None, None);
            }
            for arg in args {
                resolve_expr_collect(arg, relations, targets, path)?
            }
        }
        ExprKind::Array(args, _)
        | ExprKind::ArrayRows(_, args)
        | ExprKind::Call(_, args)
        | ExprKind::RoutineCall(_, args)
        | ExprKind::Exists(_, args)
        | ExprKind::Row(args)
        | ExprKind::AtZone(args)
        | ExprKind::Coalesce(args)
        | ExprKind::NullIf(args)
        | ExprKind::MinMax(_, args) => {
            for arg in args {
                resolve_expr_collect(arg, relations, targets, path)?;
            }
        }
        ExprKind::Case(branches, other, test) => {
            if let Some(test) = test {
                resolve_expr_collect(test, relations, targets, path)?;
            }
            for (condition, value) in branches {
                resolve_expr_collect(condition, relations, targets, path)?;
                resolve_expr_collect(value, relations, targets, path)?;
            }
            resolve_expr_collect(other, relations, targets, path)?;
        }
        ExprKind::ArrayProbe(left, _) | ExprKind::InSelect(left, ..) => {
            resolve_expr_collect(left, relations, targets, path)?
        }
        ExprKind::In(left, args, _) => {
            resolve_expr_collect(left, relations, targets, path)?;
            // The scalar-array IN transformation chooses the regclass
            // element type before resolving its equality operator to oid.
            // Resolve names here so cached plans track every referenced OID.
            let names = args.len() > 1
                && matches!(left.kind, ExprKind::Cast(_, Type::Regclass, ..))
                && args
                    .iter()
                    .all(|arg| matches!(arg.kind, ExprKind::Literal(_, Type::Unknown)));
            for arg in args {
                if names {
                    arg.kind = ExprKind::Cast(Box::new(arg.clone()), Type::Regclass, None, None);
                }
                resolve_expr_collect(arg, relations, targets, path)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn source(
    source: &mut Source,
    relations: &RelationNames,
    targets: &mut Vec<u32>,
    path: super::SearchPath,
) -> Result<()> {
    match source {
        Source::Table(..) | Source::Only(..) | Source::Working(_) => {}
        Source::Derived(query, ..) | Source::Recursive(query, ..) => {
            targets.extend(resolve_select(query, relations, path)?)
        }
        Source::PartitionOrdinal(name, args, ..) | Source::Function(name, args)
            if matches!(
                name.as_str(),
                "pg_partition_ancestors" | "pg_partition_tree"
            ) =>
        {
            for arg in args {
                if matches!(arg.kind, ExprKind::Literal(_, Type::Unknown)) {
                    arg.kind = ExprKind::Cast(Box::new(arg.clone()), Type::Regclass, None, None);
                }
                resolve_expr_collect(arg, relations, targets, path)?;
            }
        }
        Source::Sample(_, _, _, args)
        | Source::TableFunction(_, args, ..)
        | Source::PartitionOrdinal(_, args, ..)
        | Source::Function(_, args)
        | Source::Series(_, args)
        | Source::Subscripts(_, args) => {
            for arg in args {
                resolve_expr_collect(arg, relations, targets, path)?;
            }
        }
        Source::Using(left, right, ..) => {
            self::source(left, relations, targets, path)?;
            self::source(right, relations, targets, path)?;
        }
        Source::Join(left, right, condition, _) => {
            self::source(left, relations, targets, path)?;
            self::source(right, relations, targets, path)?;
            resolve_expr_collect(condition, relations, targets, path)?;
        }
    }
    Ok(())
}

pub(crate) fn resolve_select(
    select: &mut Select,
    relations: &RelationNames,
    path: super::SearchPath,
) -> Result<Vec<u32>> {
    let mut targets = Vec::new();
    for item in &mut select.items {
        if let Item::Subscripts(query, ..) = item {
            targets.extend(resolve_select(query, relations, path)?);
        } else if let Item::Expr(expr, _) = item {
            resolve_expr_collect(expr, relations, &mut targets, path)?;
        }
    }
    for entry in &mut select.sources {
        source(entry, relations, &mut targets, path)?;
    }
    for expr in [&mut select.filter, &mut select.limit, &mut select.offset]
        .into_iter()
        .flatten()
    {
        resolve_expr_collect(expr, relations, &mut targets, path)?;
    }
    for expr in select.group_by.iter_mut().chain(&mut select.having) {
        resolve_expr_collect(expr, relations, &mut targets, path)?;
    }
    for query in &mut select.memberships {
        targets.extend(resolve_select(query, relations, path)?);
    }
    for (_, arm) in &mut select.unions {
        targets.extend(resolve_select(arm, relations, path)?);
    }
    for expr in select
        .order
        .iter_mut()
        .map(|(e, _)| e)
        .chain(select.distinct_on.iter_mut())
    {
        resolve_expr_collect(expr, relations, &mut targets, path)?;
    }
    Ok(targets)
}

pub(crate) fn resolve_rows(
    rows: &mut [Vec<Expr>],
    relations: &RelationNames,
    path: super::SearchPath,
) -> Result<Vec<u32>> {
    let mut targets = Vec::new();
    for row in rows {
        for expr in row {
            resolve_expr_collect(expr, relations, &mut targets, path)?;
        }
    }
    Ok(targets)
}

pub(crate) fn validate_targets(targets: &[u32], relations: &RelationNames) -> Result<()> {
    if targets.iter().any(|oid| {
        catalog_name(*oid).is_none()
            && !relations
                .names
                .values()
                .chain(relations.temporary.values())
                .any(|value| value == oid)
    }) {
        return Err(SqlError::new(
            "0A000",
            "prepared regclass target no longer exists; prepare the statement again",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn empty_context_hides_public_input_and_qualifies_output() {
        let names = RelationNames {
            names: BTreeMap::from([
                ("target".into(), 16384),
                ("a.b".into(), 16385),
                ("select".into(), 16386),
            ]),
            ..Default::default()
        };
        let empty = super::super::SearchPath::Empty;
        for name in ["target", "\"a.b\"", "\"select\""] {
            assert_eq!(
                input_with_path(name, Some(&names), empty).unwrap_err().code,
                "42P01"
            );
            let qualified = format!("public.{name}");
            let oid = input_with_path(&qualified, Some(&names), empty).unwrap();
            assert_eq!(output_with_path(oid, Some(&names), empty), qualified);
            assert_eq!(input(name, Some(&names)).unwrap(), oid);
        }
        assert_eq!(
            input_with_path("pg_type", Some(&names), empty).unwrap(),
            1247
        );
        assert_eq!(output_with_path(1247, Some(&names), empty), "pg_type");
        assert_eq!(
            input_with_path("16384", Some(&names), empty).unwrap(),
            16384
        );
        assert_eq!(input_with_path("-", Some(&names), empty).unwrap(), 0);
        assert_eq!(
            output_with_path(u32::MAX, Some(&names), empty),
            "4294967295"
        );
    }

    #[test]
    fn context_conversions_keep_resolution_scope_and_catalog_unchanged() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE context_target (id int)", &mut catalog).unwrap();
        let names = catalog.relation_names();
        let original = names.names.clone();
        let context = EvaluationContext {
            search_path: super::super::SearchPath::Empty,
            ..Default::default()
        }
        .with_relations(&names);
        let binding: BindingContext = context.into();
        let roundtrip = binding
            .with_enums(&names.enums)
            .without_enums()
            .evaluation()
            .with_relations(&names);
        assert_eq!(roundtrip.search_path, context.search_path);
        let oid = names.names["context_target"];
        assert_eq!(
            Value::Relation(oid).wire_with_context(roundtrip),
            Some("public.context_target".into())
        );
        assert_eq!(
            cast(
                Value::Text("context_target".into()),
                Type::Text,
                Type::Regclass,
                true,
                roundtrip
            )
            .unwrap_err()
            .code,
            "42P01"
        );
        assert_eq!(
            cast(
                Value::Text("public.context_target".into()),
                Type::Text,
                Type::Regclass,
                true,
                roundtrip
            )
            .unwrap(),
            Value::Relation(oid)
        );
        assert_eq!(names.names, original);
        assert_eq!(catalog.relation_names().names, original);
        assert_eq!(input("context_target", Some(&names)).unwrap(), oid);
    }

    #[test]
    fn early_bound_literals_and_runtime_parameters_observe_empty_context() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE early_target (id int)", &mut catalog).unwrap();
        let context = EvaluationContext {
            search_path: super::super::SearchPath::Empty,
            ..Default::default()
        };
        let statement = super::super::parser::parse("SELECT 'early_target'::regclass").unwrap();
        assert_eq!(
            super::super::PreparedStatement::prepare_with_context(
                statement,
                &catalog,
                &[],
                context.into()
            )
            .err()
            .unwrap()
            .code,
            "42P01"
        );
        let statement =
            super::super::parser::parse("SELECT 'public.early_target'::regclass").unwrap();
        let plan = super::super::PreparedStatement::prepare_with_context(
            statement,
            &catalog,
            &[],
            context.into(),
        )
        .unwrap();
        let result = plan.execute_select(&catalog, &[], context).unwrap();
        assert_eq!(
            result.rows[0][0].wire_with_context(context.with_relations(&result.relations)),
            Some("public.early_target".into())
        );
        let statement = super::super::parser::parse("SELECT $1::text::regclass").unwrap();
        let plan = super::super::PreparedStatement::prepare_with_context(
            statement,
            &catalog,
            &[Type::Text],
            context.into(),
        )
        .unwrap();
        assert_eq!(
            plan.execute_select(&catalog, &[Value::Text("early_target".into())], context)
                .err()
                .unwrap()
                .code,
            "42P01"
        );
        assert!(
            plan.execute_select(
                &catalog,
                &[Value::Text("public.early_target".into())],
                context
            )
            .is_ok()
        );
    }

    #[test]
    fn relation_input_and_output_preserve_identity_and_quote_names() {
        let names = RelationNames {
            names: BTreeMap::from([("select".into(), 16384), ("Mixed Case".into(), 16385)]),
            ..Default::default()
        };
        assert_eq!(input("public.select", Some(&names)).unwrap(), 16384);
        assert_eq!(input("\"Mixed Case\"", Some(&names)).unwrap(), 16385);
        assert_eq!(output(16384, Some(&names)), "\"select\"");
        assert_eq!(output(16385, Some(&names)), "\"Mixed Case\"");
        assert_eq!(input("01247", Some(&names)).unwrap(), 679);
        assert_eq!(input("-", Some(&names)).unwrap(), 0);
        assert_eq!(output(0, Some(&names)), "-");
        assert_eq!(output(u32::MAX, Some(&names)), "4294967295");
        for text in ["-1", "+1247", " 1247 "] {
            assert_eq!(input(text, Some(&names)).unwrap_err().code, "42P01");
        }
    }

    #[test]
    fn stored_relations_are_unsigned_values_without_implicit_dependencies() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE target (id int)", &mut catalog).unwrap();
        run("CREATE TABLE refs (r regclass)", &mut catalog).unwrap();
        run(
            "INSERT INTO refs VALUES ('target'::regclass), ('4294967295'::regclass), (NULL)",
            &mut catalog,
        )
        .unwrap();
        let before = run("SELECT r FROM refs", &mut catalog).unwrap();
        assert_eq!(
            before.rows[0][0]
                .wire_with_context(EvaluationContext::default().with_relations(&before.relations)),
            Some("target".into())
        );
        run("DROP TABLE target", &mut catalog).unwrap();
        run("CREATE TABLE target (id int)", &mut catalog).unwrap();
        let after = run("SELECT r FROM refs", &mut catalog).unwrap();
        assert_eq!(before.rows, after.rows);
        assert_ne!(
            before.relations.names["target"],
            after.relations.names["target"]
        );
        catalog.validate().unwrap();
    }

    #[test]
    fn regclass_parameter_inference_and_numeric_comparison_are_real() {
        let mut catalog = Catalog::default();
        run("CREATE SEQUENCE seq", &mut catalog).unwrap();
        for sql in [
            "SELECT nextval('seq'::text::regclass)",
            "CREATE TABLE defaults (n bigint DEFAULT nextval('seq'::text::regclass))",
            "CREATE TABLE defaults (n text DEFAULT 'pg_type'::regclass::text)",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "0A000", "{sql}");
        }
        let statement = crate::sql::PreparedStatement::prepare(
            crate::sql::parser::parse("SELECT $1::regclass").unwrap(),
            &catalog,
            &[],
        )
        .unwrap();
        assert_eq!(statement.parameter_types(), &[Type::Regclass]);
        let result = run(
            "SELECT 'pg_type'::regclass = 1247::oid, NULL::regclass IS NULL",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            result.rows,
            vec![vec![Value::Bool(true), Value::Bool(true)]]
        );
    }
}
