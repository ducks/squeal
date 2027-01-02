mod access_method;
mod alter_default;
mod alter_not_null;
mod attribute_stats;
mod bitmap_count_join;
mod brin;
#[cfg(test)]
mod capacity_tests;
mod catalog_drops;
pub(super) mod catalog_links;
#[cfg(test)]
mod catalog_tests;
mod change_column;
mod checks;
mod cluster;
mod column_catalogs;
mod command_ids;
mod comments;
mod constraint_catalog;
mod correlated;
#[cfg(test)]
mod current_timestamp_tests;
pub(super) mod currtid;
mod databases;
mod defaults;
mod delete;
mod dictionaries;
mod distinct_count;
mod distinct_on;
mod distinct_routines;
mod drop_tables;
pub(super) mod dynamic;
mod explain;
mod folding;
mod foreign;
mod gist;
mod heap;
mod index_attribute;
mod index_definition;
mod join_using;
mod large_order;
mod lateral_spatial;
mod lateral_values;
mod mutation;
mod ordered_product;
mod ordered_sum;
mod parameter_or;
mod predicate;
mod project_set;
pub(super) mod replica;
mod row_target;
mod sample;
mod sample_group;
mod search_config;
pub(super) mod series;
mod series_plan;
mod server_views;
pub(super) mod subscripts;
mod table_function;
mod table_key;
mod table_plan;
mod tid_join;
mod tid_plan;
mod toast;
mod truncate;
mod unlogged;
mod update;
pub(super) use mutation::Mutation;
mod casts;
mod delta;
mod enum_catalog;
mod extensions;
mod foreign_key;
mod generated;
mod gin_array;
mod grouping;
mod login;
mod parallel_distinct;
mod parallel_group;
mod window;
use super::parser::Generation;
mod btree_class;
pub(super) mod class_validation;
mod comparison;
mod hash_class;
pub(super) mod hash_partition;
#[cfg(test)]
mod hstore_tests;
mod index;
mod index_effects;
mod index_predicate;
mod inheritance;
mod materialized;
mod materialized_select;
pub(super) mod membership;
mod merge_counts;
#[cfg(test)]
mod namespace_tests;
mod operator;
mod operator_data;
mod ordered_index;
pub(super) mod partition_constraint;
mod partition_lookup;
mod partition_order;
mod partition_row;
mod primary_key;
mod range_partition;
mod reindex;
mod table_like;
#[cfg(test)]
mod trigram_tests;
mod tuple_range;
#[cfg(test)]
mod unaccent_tests;
mod vacuum;
#[cfg(test)]
mod vector_tests;
mod view_cursor;
mod view_definition;
mod view_execution;
mod view_projection;
mod view_query;
mod views;
pub(crate) use delta::CatalogDelta;
mod aggregate;
#[cfg(test)]
mod join_tests;
mod multivariate;
mod namespaces;
mod not_null;
mod privileges;
mod procedures;
#[cfg(test)]
mod read_perf_tests;
mod recursive;
mod relation_estimates;
mod relation_identity;
mod reloptions;
mod restore_stats;
mod routines;
mod scoped;
mod user_aggregates;
pub(super) use routines::builtin_signatures;
mod rows;
pub(super) mod rules;
mod sequence_catalog;
mod sequence_ownership;
pub(super) mod serial;
mod system_catalogs;
mod tablespaces;
mod temporary;
pub(super) use temporary::resolves_schema;
#[cfg(test)]
mod timestamptz_tests;
pub(super) mod triggers;
mod typed;
mod union;
#[cfg(test)]
mod validation_perf_tests;
#[cfg(test)]
mod wide_tests;
mod write;
use super::bind::{self, Bound, Column, Kind};
use super::parser::{Expr, IndexKind, Item, Select, Source, Statement};
use super::relation::RelationName;
use super::types::*;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
pub(super) use write::{PreparedInsert, validate_assignment};
#[cfg(test)]
pub(super) use write::{prepare_insert, prepare_insert_with_inferred_parameters};
pub(super) use write::{prepare_insert_select, prepare_utility};
pub(super) use write::{prepare_insert_values, prepare_insert_with_context};

pub(super) fn builtin_description_cache_bytes() -> usize {
    let table = system_catalogs::table("pg_description").expect("built-in description catalog");
    table.metadata_bytes() + table.rows.bytes()
}

pub(super) fn builtin_type_cache_bytes() -> usize {
    let types = system_catalogs::table("pg_type").expect("built-in type catalog");
    types.metadata_bytes() + types.rows.bytes()
}

const MAX_COLUMNS: usize = 128;
// Independent ordinary heaps use PostgreSQL's physical attribute limit.
const MAX_HEAP_COLUMNS: usize = 1600;
const MAX_SOURCE_COLUMNS: usize = 512;
const MAX_RELATIONS: usize = 1024;
const MAX_ROWS: usize = 10000;
const MAX_TABLE_ROWS: usize = 100_000;
const MAX_CATALOG_BYTES: usize = 3 * MAX_BYTES;
const MAX_BYTES: usize = 32 * 1024 * 1024;
#[derive(Clone, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    #[serde(skip)]
    pub(in crate::sql) database_name: String,
    #[serde(skip)]
    pub(in crate::sql) database_oid: u32,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    databases: BTreeMap<String, databases::Entry>,
    #[serde(skip_serializing_if = "foreign::Registry::empty")]
    foreign: Box<foreign::Registry>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    methods: BTreeMap<String, access_method::Method>,
    #[serde(skip_serializing_if = "login::Events::empty")]
    events: login::Events,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hash_classes: Vec<hash_class::Definition>,
    #[serde(skip_serializing_if = "super::large_object::Registry::empty")]
    pub(super) objects: super::large_object::Registry,
    #[serde(skip_serializing_if = "search_config::Registry::empty")]
    search: search_config::Registry,
    #[serde(skip_serializing_if = "hash_partition::Partitions::empty")]
    partitions: Box<hash_partition::Partitions>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    materializations: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    unpopulated: BTreeSet<u32>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    range_keys: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    relation_estimates: BTreeMap<u32, relation_estimates::Estimates>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    index_nodes: BTreeMap<u32, u32>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    statistics: BTreeMap<u32, multivariate::Entry>,
    relation_comments: BTreeMap<u32, BTreeMap<u32, String>>,
    routines: super::routines::Registry,
    #[serde(skip)]
    column_catalogs: column_catalogs::ColumnCatalogs,
    #[serde(skip)]
    class_catalog: std::sync::OnceLock<Box<Table>>,
    #[serde(skip)]
    temporary: Option<Box<temporary::Temporary>>,
    #[serde(skip)]
    routine_catalog: std::sync::OnceLock<Box<Table>>,
    #[serde(skip)]
    aggregate_table: std::sync::OnceLock<Box<Table>>,
    #[serde(default, skip_serializing_if = "tablespaces::Spaces::empty")]
    spaces: tablespaces::Spaces,
    namespaces: namespaces::Namespaces,
    tables: BTreeMap<String, Table>,
    views: BTreeMap<String, String>,
    #[serde(default)]
    sequences: BTreeMap<String, super::sequence::Definition>,
    #[serde(default)]
    sequence_format: Option<u8>,
    #[serde(default)]
    next_sequence_id: Option<u64>,
    #[serde(default)]
    sequence_ids: BTreeMap<String, u64>,
    #[serde(default)]
    sequence_values: BTreeMap<u64, super::sequence::State>,
    // Like newly created sequences, restarted values remain local until commit.
    #[serde(skip)]
    pub(super) restarted_sequences: BTreeMap<u64, u64>,
    ownership_format: Option<u8>,
    sequence_owners: BTreeMap<u64, sequence_ownership::Owner>,
    relation_format: Option<u8>,
    next_relation_oid: Option<u64>,
    relation_oids: BTreeMap<String, u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    enums: Option<super::enums::Registry>,
    #[serde(skip)]
    range_catalog: std::sync::OnceLock<Box<Table>>,
    #[serde(skip)]
    enum_type_catalog: std::sync::OnceLock<Box<Table>>,
    #[serde(skip)]
    enum_label_catalog: std::sync::OnceLock<Box<Table>>,
    #[serde(skip)]
    namespace_catalog: std::sync::OnceLock<Box<Table>>,
    #[serde(skip)]
    extension_catalog: std::sync::OnceLock<Box<Table>>,
    #[serde(skip)]
    description_catalog: std::sync::OnceLock<Box<Table>>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            database_name: "postgres".into(),
            database_oid: 5,
            databases: Default::default(),
            foreign: Default::default(),
            methods: Default::default(),
            events: Default::default(),
            partitions: Default::default(),
            range_keys: BTreeMap::new(),
            hash_classes: Vec::new(),
            objects: Default::default(),
            search: Default::default(),
            materializations: BTreeMap::new(),
            unpopulated: BTreeSet::new(),
            relation_estimates: Default::default(),
            index_nodes: Default::default(),
            statistics: Default::default(),
            relation_comments: Default::default(),
            routines: Default::default(),
            column_catalogs: Default::default(),
            class_catalog: Default::default(),
            temporary: None,
            routine_catalog: Default::default(),
            aggregate_table: Default::default(),
            spaces: Default::default(),
            namespaces: Default::default(),
            tables: BTreeMap::new(),
            views: BTreeMap::new(),
            sequences: BTreeMap::new(),
            sequence_format: Some(1),
            next_sequence_id: Some(1),
            sequence_ids: BTreeMap::new(),
            sequence_values: BTreeMap::new(),
            restarted_sequences: Default::default(),
            ownership_format: Some(1),
            sequence_owners: BTreeMap::new(),
            relation_format: Some(1),
            next_relation_oid: Some(relation_identity::FIRST_USER_OID),
            relation_oids: BTreeMap::new(),
            enums: Some(super::enums::Registry::default()),
            range_catalog: std::sync::OnceLock::new(),
            enum_type_catalog: std::sync::OnceLock::new(),
            enum_label_catalog: std::sync::OnceLock::new(),
            namespace_catalog: std::sync::OnceLock::new(),
            extension_catalog: std::sync::OnceLock::new(),
            description_catalog: std::sync::OnceLock::new(),
        }
    }
}

impl<'de> serde::Deserialize<'de> for Catalog {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Stored {
            #[serde(default)]
            databases: BTreeMap<String, databases::Entry>,
            #[serde(default)]
            foreign: Box<foreign::Registry>,
            #[serde(default)]
            methods: BTreeMap<String, access_method::Method>,
            #[serde(default)]
            partitions: Box<hash_partition::Partitions>,
            #[serde(default)]
            range_keys: BTreeMap<String, Vec<String>>,
            #[serde(default)]
            hash_classes: Vec<hash_class::Definition>,
            #[serde(default)]
            objects: super::large_object::Registry,
            #[serde(default)]
            search: search_config::Registry,
            #[serde(default)]
            materializations: BTreeMap<String, String>,
            #[serde(default)]
            unpopulated: BTreeSet<u32>,
            #[serde(default)]
            events: login::Events,
            #[serde(default)]
            relation_estimates: BTreeMap<u32, relation_estimates::Estimates>,
            #[serde(default)]
            index_nodes: BTreeMap<u32, u32>,
            #[serde(default)]
            statistics: BTreeMap<u32, multivariate::Entry>,
            #[serde(default)]
            relation_comments: BTreeMap<u32, BTreeMap<u32, String>>,
            #[serde(default)]
            routines: super::routines::Registry,
            #[serde(default)]
            spaces: tablespaces::Spaces,
            #[serde(default)]
            namespaces: namespaces::Namespaces,
            tables: BTreeMap<String, Table>,
            #[serde(default)]
            views: BTreeMap<String, String>,
            #[serde(default)]
            sequences: BTreeMap<String, super::sequence::Definition>,
            sequence_format: Option<u8>,
            next_sequence_id: Option<u64>,
            sequence_ids: Option<BTreeMap<String, u64>>,
            sequence_values: Option<BTreeMap<u64, super::sequence::State>>,
            ownership_format: Option<u8>,
            sequence_owners: Option<BTreeMap<u64, sequence_ownership::Owner>>,
            relation_format: Option<u8>,
            next_relation_oid: Option<u64>,
            relation_oids: Option<BTreeMap<String, u32>>,
            enums: Option<super::enums::Registry>,
        }
        let stored = Stored::deserialize(deserializer)?;
        if stored.relation_format.is_some() != stored.next_relation_oid.is_some()
            || stored.relation_format.is_some() != stored.relation_oids.is_some()
        {
            return Err(serde::de::Error::custom(
                "invalid stored relation identity format",
            ));
        }
        if stored.ownership_format.is_some() != stored.sequence_owners.is_some() {
            return Err(serde::de::Error::custom(
                "invalid stored sequence ownership format",
            ));
        }
        if stored.sequence_format.is_some()
            && (stored.next_sequence_id.is_none()
                || stored.sequence_ids.is_none()
                || stored.sequence_values.is_none())
        {
            return Err(serde::de::Error::custom("invalid stored sequence state"));
        }
        if stored.sequence_format.is_none()
            && (stored.next_sequence_id.is_some()
                || stored.sequence_ids.is_some()
                || stored.sequence_values.is_some())
        {
            return Err(serde::de::Error::custom("invalid stored sequence format"));
        }
        Ok(Self {
            database_name: "postgres".into(),
            database_oid: 5,
            databases: stored.databases,
            foreign: stored.foreign,
            methods: stored.methods,
            events: stored.events,
            partitions: stored.partitions,
            range_keys: stored.range_keys,
            hash_classes: stored.hash_classes,
            objects: stored.objects,
            search: stored.search,
            materializations: stored.materializations,
            unpopulated: stored.unpopulated,
            relation_estimates: stored.relation_estimates,
            index_nodes: stored.index_nodes,
            statistics: stored.statistics,
            relation_comments: stored.relation_comments,
            routines: stored.routines,
            column_catalogs: Default::default(),
            class_catalog: Default::default(),
            temporary: None,
            routine_catalog: Default::default(),
            aggregate_table: Default::default(),
            spaces: stored.spaces,
            namespaces: stored.namespaces,
            tables: stored.tables,
            views: stored.views,
            sequences: stored.sequences,
            sequence_format: stored.sequence_format,
            next_sequence_id: stored.next_sequence_id,
            sequence_ids: stored.sequence_ids.unwrap_or_default(),
            sequence_values: stored.sequence_values.unwrap_or_default(),
            restarted_sequences: Default::default(),
            ownership_format: stored.ownership_format,
            sequence_owners: stored.sequence_owners.unwrap_or_default(),
            relation_format: stored.relation_format,
            next_relation_oid: stored.next_relation_oid,
            relation_oids: stored.relation_oids.unwrap_or_default(),
            enums: Some(stored.enums.unwrap_or_else(|| super::enums::Registry {
                vector: super::vector_catalog::State::LegacyBootstrap,
                ..Default::default()
            })),
            range_catalog: std::sync::OnceLock::new(),
            enum_type_catalog: std::sync::OnceLock::new(),
            enum_label_catalog: std::sync::OnceLock::new(),
            namespace_catalog: std::sync::OnceLock::new(),
            extension_catalog: std::sync::OnceLock::new(),
            description_catalog: std::sync::OnceLock::new(),
        })
    }
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    heap: Option<Box<heap::Layout>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    unlogged: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    autovacuum_disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    options: Option<Box<reloptions::Storage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tablespace: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    estimated_rows: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    null_counts: Option<(usize, Vec<usize>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attribute_stats: Vec<attribute_stats::Entry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parents: Vec<String>,
    // Physical slots in merged parent order, omitted for a prefix layout.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    inherited_slots: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dropped_slots: Vec<change_column::Dropped>,
    // Explicitly declared physical slots on an INHERITS child. A local
    // column can also be inherited from one or more immediate parents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    declared_local: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    foreign_keys: Vec<foreign_key::Definition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    triggers: Vec<triggers::Definition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rules: Vec<rules::Rule>,
    #[serde(default)]
    unique_indexes: Vec<index::Definition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ordered_indexes: Vec<ordered_index::Definition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gist_indexes: Vec<gist::Definition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    brin_indexes: Vec<brin::Definition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    // Both GIN and hash postings use the original serialized field name.
    gin_indexes: Vec<gin_array::Definition>,
    #[serde(default)]
    primary_key: Option<primary_key::Definition>,
    #[serde(default)]
    checks: BTreeMap<String, String>,
    columns: Vec<Column>,
    rows: rows::Rows,
    #[serde(default)]
    not_null: BTreeSet<usize>,
    #[serde(default)]
    not_null_format: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replica: Option<Box<replica::Identity>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    constraint_oids: BTreeMap<String, constraint_catalog::Identity>,
    #[serde(default)]
    not_null_names: Option<BTreeMap<usize, String>>,
    #[serde(default)]
    defaults: BTreeMap<usize, defaults::StoredDefault>,
}

pub struct SelectSnapshot {
    inner: std::sync::Arc<SnapshotData>,
}

pub(super) struct SnapshotData {
    catalog: Catalog,
    payload_bytes: usize,
}

impl SnapshotData {
    pub(super) fn references_table(&self, name: &str) -> bool {
        self.catalog.tables.contains_key(name)
    }
}

impl SelectSnapshot {
    pub fn payload_bytes(&self) -> usize {
        self.inner.payload_bytes
    }

    pub(super) fn catalog(&self) -> &Catalog {
        &self.inner.catalog
    }

    pub(super) fn lease(&self) -> std::sync::Weak<SnapshotData> {
        std::sync::Arc::downgrade(&self.inner)
    }
}

pub(super) fn collect_query_sources<'a>(
    select: &'a Select,
    names: &mut BTreeSet<&'a RelationName>,
) -> Result<()> {
    fn sources<'a>(
        source: &'a Source,
        names: &mut BTreeSet<&'a RelationName>,
        depth: usize,
    ) -> Result<()> {
        if depth > 64 {
            return Err(limit("join nesting limit exceeded"));
        }
        match source {
            Source::Sample(name, ..) | Source::Table(name, _) | Source::Only(name, _) => {
                names.insert(name);
            }
            Source::Working(_) => {}
            Source::Recursive(query, ..) | Source::Derived(query, ..) => {
                collect_query_sources(query, names)?
            }
            Source::PartitionOrdinal(name, ..) | Source::Function(name, _)
                if matches!(
                    name.as_str(),
                    "pg_partition_ancestors" | "pg_partition_tree"
                ) =>
            {
                names.insert(&partition_lookup::CLASS);
                names.insert(&partition_lookup::INHERITS);
            }
            Source::TableFunction(..)
            | Source::PartitionOrdinal(..)
            | Source::Function(..)
            | Source::Series(..)
            | Source::Subscripts(..) => {}
            Source::Join(left, right, _, _) | Source::Using(left, right, ..) => {
                sources(left, names, depth + 1)?;
                sources(right, names, depth + 1)?;
            }
        }
        Ok(())
    }
    for source in &select.sources {
        sources(source, names, 0)?;
    }
    for query in &select.memberships {
        collect_query_sources(query, names)?;
    }
    for (_, arm) in &select.unions {
        collect_query_sources(arm, names)?;
    }
    Ok(())
}

impl Catalog {
    pub(super) fn tables_empty(&self) -> bool {
        self.tables.is_empty() && self.views.is_empty() && self.sequences.is_empty()
    }
    pub(super) fn copy_estimates(&mut self, source: &Self, target: Option<&RelationName>) {
        for (name, table) in &mut self.tables {
            if target.is_some_and(|t| &t.name != name)
                || self.relation_oids.get(name) != source.relation_oids.get(name)
            {
                continue;
            }
            if let Some(updated) = source.tables.get(name) {
                table.estimated_rows = updated.estimated_rows;
                for key in std::iter::once(name.as_str()).chain(table.index_names()) {
                    if let Some(oid) = self.relation_oids.get(key) {
                        if !source.relation_estimates.contains_key(oid) {
                            self.relation_estimates.remove(oid);
                        }
                    }
                }
            }
        }
        self.class_catalog.take();
    }

    pub(super) fn compact_rows(&mut self, target: Option<&RelationName>) {
        for (name, table) in &mut self.tables {
            if target.is_none_or(|t| &t.name == name) {
                let truncate = table.options.as_ref().is_none_or(|opts| {
                    !opts
                        .main
                        .iter()
                        .filter_map(|v| v.strip_prefix("vacuum_truncate="))
                        .any(|v| {
                            matches!(
                                v.to_ascii_lowercase().as_str(),
                                "false" | "0" | "off" | "no"
                            )
                        })
                });
                if table.rows.is_empty() && truncate && self.temporary.is_some() {
                    table.heap = None;
                }
                table.rows.compact();
            }
        }
    }

    pub(super) fn result_columns(&self, registry: &mut super::enums::Registry) {
        for (name, table) in &self.tables {
            registry.row_columns.insert(
                name.clone(),
                table
                    .columns
                    .iter()
                    .map(|c| (c.name.clone(), c.ty))
                    .collect(),
            );
        }
    }

    pub(super) fn contains_table(&self, name: &str) -> bool {
        self.tables.contains_key(name)
    }

    #[cfg(test)]
    pub(super) fn snapshot_for_select(
        &self,
        select: &Select,
        budget: usize,
    ) -> Result<SelectSnapshot> {
        self.snapshot_for_select_with_path(select, budget, super::SearchPath::Public)
    }

    pub(super) fn snapshot_for_select_with_path(
        &self,
        select: &Select,
        budget: usize,
        path: super::SearchPath,
    ) -> Result<SelectSnapshot> {
        let mut names = BTreeSet::new();
        collect_query_sources(select, &mut names)?;
        if let Some(snapshot) = self.snapshot_view_select(&names, budget, path)? {
            return Ok(snapshot);
        }
        self.snapshot_tables_with_path(names, budget, path)
    }

    fn snapshot_tables_with_path(
        &self,
        mut names: BTreeSet<&RelationName>,
        budget: usize,
        path: super::SearchPath,
    ) -> Result<SelectSnapshot> {
        fn charge(bytes: &mut usize, amount: usize, budget: usize) -> Result<()> {
            *bytes = bytes
                .checked_add(amount)
                .filter(|total| *total <= budget)
                .ok_or_else(|| limit("portal snapshot memory limit exceeded"))?;
            Ok(())
        }
        // pg_class needs the complete live relation list before the snapshot
        // projects away relations unrelated to the query.
        let classes = names
            .iter()
            .find(|n| n.catalog_visible() && n.name == "pg_class")
            .map(|name| table_with_path(self, name, path))
            .transpose()?;
        let procedures = names
            .iter()
            .find(|n| n.catalog_visible() && n.name == "pg_proc")
            .map(|name| table_with_path(self, name, path))
            .transpose()?;
        let mut columns = Vec::new();
        for relation in [
            "pg_attribute",
            "pg_init_privs",
            "pg_cast",
            "pg_shdepend",
            "pg_largeobject",
            "pg_largeobject_metadata",
            "pg_replication_origin",
            "pg_depend",
            "pg_authid",
            "pg_policy",
            "pg_roles",
            "pg_statistic_ext",
            "pg_attrdef",
            "pg_index",
            "pg_constraint",
            "pg_event_trigger",
            "pg_database",
            "pg_inherits",
            "pg_stats",
            "pg_statistic",
            "pg_opclass",
            "pg_opfamily",
            "pg_operator",
            "pg_am",
            "pg_amproc",
            "pg_amop",
            "pg_tablespace",
        ]
        .into_iter()
        .chain(catalog_links::DYNAMIC.iter().copied())
        {
            if let Some(name) = names
                .iter()
                .find(|n| n.catalog_visible() && n.name == relation)
            {
                columns.push((relation, table_with_path(self, name, path)?));
            }
        }
        names.retain(|name| !(name.catalog_visible() && system_catalogs::is_reserved(&name.name)));
        // Resolve every spelling before deduplication: an invalid schema must
        // not disappear merely because another source has the same base name.
        for name in &names {
            table_with_path(self, name, path)?;
        }
        let descendants: Vec<_> = names
            .iter()
            .flat_map(|name| self.descendants(&name.name))
            .map(|child| RelationName::new(Some("public".into()), child.to_owned()))
            .collect();
        let mut names = names;
        names.extend(descendants.iter());
        let mut public_names = BTreeSet::new();
        names.retain(|name| public_names.insert(name.name.as_str()));
        let mut bytes = 0;
        charge(
            &mut bytes,
            std::mem::size_of::<SelectSnapshot>()
                + std::mem::size_of::<SnapshotData>()
                + 2 * std::mem::size_of::<usize>(),
            budget,
        )?;
        // Account retained values, vectors, identifiers, and conservative map-node
        // overhead before retaining any table. Shared rows still pay the full
        // logical charge. Multiple aliases share one snapshot table.
        for name in &names {
            let table = table_with_path(self, name, path)?;
            for index in table.index_names() {
                charge(&mut bytes, relation_identity::entry_bytes(index), budget)?;
            }
            if self.relation_format.is_some() {
                charge(
                    &mut bytes,
                    relation_identity::entry_bytes(&name.name),
                    budget,
                )?;
            }
            charge(
                &mut bytes,
                std::mem::size_of::<Table>()
                    + 1024
                    + name.name.len()
                    + table.not_null.len() * (std::mem::size_of::<usize>() + 64)
                    + table.metadata_bytes(),
                budget,
            )?;
            for default in table.defaults.values() {
                charge(&mut bytes, default.bytes(), budget)?;
            }
            for row in &table.rows {
                charge(&mut bytes, std::mem::size_of::<Vec<Value>>(), budget)?;
                for value in row {
                    charge(
                        &mut bytes,
                        std::mem::size_of::<Value>()
                            + match value {
                                Value::Range(v) => v.bytes(),
                                Value::MultiRange(_) | Value::Int4MultiRange(_) => value.bytes(),
                                Value::Scalar(_, text)
                                | Value::Bits(text)
                                | Value::Text(text)
                                | Value::Json(text) => text.len(),
                                Value::Enum(v) => v.label.len(),
                                Value::Halfvec(v) => v.bytes(),
                                Value::Vector(v) => v.bytes(),
                                Value::Hstore(_, v) => v.bytes(),
                                Value::Bytes(bytes) => bytes.len(),
                                Value::Array(value) => super::array::heap_bytes(value),
                                Value::Jsonb(value) => super::jsonb::heap_bytes(value),
                                _ => 0,
                            },
                        budget,
                    )?;
                }
            }
        }
        let mut dependencies = BTreeSet::new();
        for name in &names {
            dependencies.extend(
                table_with_path(self, name, path)?
                    .defaults
                    .values()
                    .filter_map(defaults::StoredDefault::sequence_id),
            );
        }
        for id in &dependencies {
            let (name, definition, _) = self
                .sequence(*id)
                .ok_or_else(|| limit("stored column default references missing sequence"))?;
            charge(&mut bytes, definition.bytes(name), budget)?;
            if self.relation_format.is_some() {
                charge(&mut bytes, relation_identity::entry_bytes(name), budget)?;
            }
            if let Some(owner) = self.sequence_owners.get(id) {
                if public_names.contains(owner.table.as_str()) {
                    charge(&mut bytes, owner.bytes(), budget)?;
                }
            }
        }
        charge(&mut bytes, self.enum_types().bytes() * 2, budget)?;
        charge(&mut bytes, self.namespaces.bytes() * 2, budget)?;
        charge(&mut bytes, self.routines.bytes() * 2, budget)?;
        charge(&mut bytes, self.comment_bytes() * 2, budget)?;
        charge(&mut bytes, self.objects.size(), budget)?;
        charge(&mut bytes, self.search.size(), budget)?;
        if columns
            .iter()
            .any(|(name, _)| catalog_links::DYNAMIC.contains(name))
        {
            charge(&mut bytes, column_catalogs::LINK_CACHE_BYTES, budget)?;
        }
        let mut catalog = Catalog {
            objects: self.objects.clone(),
            search: self.search.clone(),
            relation_comments: self.relation_comments.clone(),
            routines: self.routines.clone(),
            namespaces: self.namespaces.clone(),
            enums: self.enums.clone(),
            next_sequence_id: self.next_sequence_id,
            sequence_format: self.sequence_format,
            relation_format: self.relation_format,
            next_relation_oid: self.next_relation_oid,
            ..Catalog::default()
        };
        let definitions = self.index_definitions();
        charge(&mut bytes, definitions.bytes, budget)?;
        catalog.column_catalogs.definitions = std::sync::OnceLock::from(definitions);
        // pg_class can supply OIDs for relations not otherwise present in
        // this portal. Other snapshots compute sizes from retained sources.
        if classes.is_some() {
            let sizes = self.sizes();
            charge(&mut bytes, sizes.len() * 64, budget)?;
            catalog.column_catalogs.snapshot_sizes = Some(sizes);
        }
        for (name, table) in columns {
            charge(
                &mut bytes,
                std::mem::size_of::<Table>() + table.metadata_bytes() + table.rows.bytes(),
                budget,
            )?;
            catalog.column_catalogs.retain(name, table);
        }
        if let Some(classes) = classes {
            charge(
                &mut bytes,
                std::mem::size_of::<Table>() + classes.metadata_bytes() + classes.rows.bytes(),
                budget,
            )?;
            catalog.class_catalog = std::sync::OnceLock::from(Box::new(classes.clone()));
        }
        if let Some(procedures) = procedures {
            charge(
                &mut bytes,
                std::mem::size_of::<Table>()
                    + procedures.metadata_bytes()
                    + procedures.rows.bytes(),
                budget,
            )?;
            catalog.routine_catalog = std::sync::OnceLock::from(Box::new(procedures.clone()));
        }
        for id in dependencies {
            let (name, definition, state) = self
                .sequence(id)
                .ok_or_else(|| limit("stored column default references missing sequence"))?;
            catalog.sequences.insert(name.into(), definition.clone());
            catalog.sequence_ids.insert(name.into(), id);
            catalog.sequence_values.insert(id, state);
            if let Some(oid) = self.relation_oids.get(name) {
                catalog.relation_oids.insert(name.into(), *oid);
            }
            // SELECT snapshots never perform DDL or publish a catalog. Project
            // lifecycle edges only when both endpoints are in this read snapshot.
            if let Some(owner) = self.sequence_owners.get(&id) {
                if public_names.contains(owner.table.as_str()) {
                    catalog.sequence_owners.insert(id, owner.clone());
                }
            }
        }
        for name in names {
            for index in table_with_path(self, name, path)?.index_names() {
                let oid = self
                    .relation_oids
                    .get(index)
                    .ok_or_else(|| limit("index identity missing"))?;
                catalog.relation_oids.insert(index.to_owned(), *oid);
            }
            if let Some(oid) = self.relation_oids.get(&name.name) {
                catalog.relation_oids.insert(name.name.clone(), *oid);
                if self.unpopulated.contains(oid) {
                    charge(&mut bytes, 32, budget)?;
                    catalog.unpopulated.insert(*oid);
                }
            }
            catalog.tables.insert(
                name.name.clone(),
                table_with_path(self, name, path)?.clone(),
            );
        }
        Ok(SelectSnapshot {
            inner: std::sync::Arc::new(SnapshotData {
                catalog,
                payload_bytes: bytes,
            }),
        })
    }
}

impl Catalog {
    fn bounded_metadata_bytes(&self) -> Result<usize> {
        let size = self.metadata_bytes();
        if size > MAX_BYTES {
            return Err(limit("stored catalog exceeds memory budget"));
        }
        Ok(size)
    }

    pub(in crate::sql) fn partitioned(&self, name: &str) -> bool {
        self.range_keys.contains_key(name)
    }

    pub fn validate(&self) -> Result<()> {
        self.validate_hash_partitions()?;
        self.validate_index_partitions()?;
        self.validate_typed_tables()?;
        for (name, keys) in &self.range_keys {
            let table = self
                .tables
                .get(name)
                .ok_or_else(|| limit("missing partition root"))?;
            if !table.rows.is_empty()
                || keys.is_empty()
                || keys.len() > 32
                || keys.iter().collect::<BTreeSet<_>>().len() != keys.len()
                || keys
                    .iter()
                    .any(|k| !table.columns.iter().any(|c| &c.name == k))
            {
                return Err(limit("invalid partition root"));
            }
        }
        self.validate_local()?;
        self.validate_hash_rows()?;
        for (name, table) in &self.tables {
            foreign_key::enforce(self, name, &table.rows, false)?;
        }
        Ok(())
    }

    fn validate_local(&self) -> Result<()> {
        self.namespaces.validate()?;
        self.namespaces.acls.validate(self)?;
        self.spaces.validate()?;
        self.validate_databases()?;
        self.foreign.validate()?;
        self.validate_methods()?;
        self.validate_casts()?;
        self.validate_routines()?;
        self.validate_events()?;
        self.validate_hash_classes()?;
        self.objects.validate()?;
        if self
            .objects
            .owners()
            .any(|owner| !self.database_owner_exists(owner))
        {
            return Err(SqlError::new("XX001", "missing large object owner"));
        }
        self.search.validate()?;
        self.validate_comments()?;
        inheritance::validate(self)?;
        self.validate_views()?;
        self.validate_materializations()?;
        if self.tables.len() + self.sequences.len() + self.views.len() + self.foreign.tables.len()
            > MAX_RELATIONS
        {
            return Err(limit("too many stored relations"));
        }
        if self
            .tables
            .values()
            .map(|table| {
                table.unique_indexes.len()
                    + table.ordered_indexes.len()
                    + table.gin_indexes.len()
                    + table.gist_indexes.len()
                    + table.brin_indexes.len()
            })
            .sum::<usize>()
            > index::MAX_INDEXES
        {
            return Err(limit("too many stored indexes"));
        }
        if self
            .tables
            .keys()
            .chain(self.sequences.keys())
            .chain(self.views.keys())
            .any(|name| self.enum_types().vector.owns_name(name))
        {
            return Err(limit(
                "stored relation conflicts with vector extension type",
            ));
        }
        self.validate_sequence_ownership()?;
        self.validate_enum_state()?;
        let mut bytes = self.metadata_bytes() + self.ownership_bytes() + self.relation_oid_bytes();
        if bytes > MAX_BYTES {
            return Err(limit("stored catalog exceeds memory budget"));
        }
        for (name, definition) in &self.sequences {
            if name.is_empty()
                || name.contains('\0')
                || system_catalogs::is_reserved(name)
                || self.tables.contains_key(name)
                || !definition.valid()
            {
                return Err(limit("invalid stored sequence definition"));
            }
            bytes += definition.bytes(name);
            if bytes > MAX_BYTES {
                return Err(limit("stored catalog exceeds memory budget"));
            }
        }
        self.validate_persistence()?;
        self.validate_sequence_state()?;
        for (name, table) in &self.tables {
            if name.is_empty()
                || system_catalogs::is_reserved(name)
                || name.contains('\0')
                || table.tablespace.is_some_and(|id| !self.spaces.contains(id))
                || table.columns.len() > MAX_HEAP_COLUMNS
                || (table.columns.len() > MAX_COLUMNS
                    && (!table.parents.is_empty() || self.partitioned(name)))
                || table.rows.len() > MAX_TABLE_ROWS
                || table
                    .estimated_rows
                    .is_some_and(|rows| rows > MAX_TABLE_ROWS)
                || !attribute_stats::valid(table)
                || table.null_counts.as_ref().is_some_and(|(sample, counts)| {
                    *sample == 0
                        || *sample > MAX_TABLE_ROWS
                        || counts.len() != table.columns.len()
                        || counts.iter().any(|n| n > sample)
                })
                || table
                    .not_null
                    .iter()
                    .any(|index| *index >= table.columns.len())
                || table
                    .defaults
                    .keys()
                    .any(|index| *index >= table.columns.len())
            {
                return Err(limit("invalid stored table shape"));
            }
            if let Some(opts) = &table.options {
                for (&slot, &modifier) in &opts.base_modifiers {
                    if modifier < 4
                        || super::numeric::packed_modifier(modifier)?.typmod() != modifier
                        || table.columns.get(slot).is_none_or(|c| {
                            !matches!(
                                self.enum_types().base.layout(c.ty),
                                Ok(super::base::Layout::Widget)
                            )
                        })
                    {
                        return Err(limit("invalid base column modifier"));
                    }
                }
                if opts.pglz.iter().copied().collect::<BTreeSet<_>>().len() != opts.pglz.len()
                    || opts.pglz.iter().any(|&slot| {
                        table
                            .columns
                            .get(slot)
                            .is_none_or(|c| !toast::compressible(c.ty))
                    })
                {
                    return Err(limit("invalid stored compression target"));
                }
                let count = opts.external.len() + opts.plain.len() + opts.main_slots.len();
                if count > 0
                    && (opts.toast_oid.is_none()
                        || count > table.columns.len()
                        || opts
                            .external
                            .iter()
                            .chain(&opts.plain)
                            .chain(&opts.main_slots)
                            .collect::<BTreeSet<_>>()
                            .len()
                            != count
                        || opts
                            .external
                            .iter()
                            .chain(&opts.plain)
                            .chain(&opts.main_slots)
                            .any(|&i| {
                                !matches!(
                                    table.columns.get(i).map(|c| c.ty),
                                    Some(Type::Text | Type::Varchar(_) | Type::Bytea)
                                )
                            }))
                {
                    return Err(limit("invalid column storage strategy"));
                }
            }
            if let Some(heap) = &table.heap {
                heap.validate(table.rows.len())?;
            }
            if table.rows.bytes() > MAX_BYTES {
                return Err(limit("stored catalog exceeds memory budget"));
            }
            if let Some(method) = table.options.as_ref().and_then(|o| o.method)
                && method != 2
                && !self.methods.values().any(|m| m.oid == method && m.heap())
            {
                return Err(limit("invalid stored table access method"));
            }
            table.validate_not_null_names()?;
            table.validate_dropped()?;

            triggers::validate(self, table)?;
            rules::validate(self, name, table)?;
            if let Some(key) = &table.primary_key {
                key.validate(table)?;
            }
            for index in &table.gist_indexes {
                index.validate(table)?;
            }
            for index in &table.brin_indexes {
                index.validate(table)?;
            }
            for index in &table.gin_indexes {
                index.validate(table)?;
                if let Some(id) = index.class {
                    if self
                        .enum_types()
                        .scalar_gin
                        .as_ref()
                        .and_then(|g| g.class(table.columns[index.column].ty))
                        != Some(id)
                    {
                        return Err(limit("missing scalar GIN class"));
                    }
                }
            }
            for index in &table.ordered_indexes {
                let before = index.bytes();
                index.bind_composites(table, self.enum_types())?;
                index.validate(table)?;
                // Recovery populates the derived key directory after the
                // original metadata charge. Account for its allocation too.
                bytes = write::catalog_budget(bytes, index.bytes().saturating_sub(before))?;
            }
            for index in &table.unique_indexes {
                index.keys(table)?;
            }
            table.validate_replica()?;
            let generated = generated::Plan::compile(&table.columns, &table.defaults)?;
            let mut check_plan = checks::active(table, self)?;
            check_plan.retain(|(label, _)| {
                !table
                    .constraint_oids
                    .get(label)
                    .is_some_and(|id| id.unvalidated)
            });
            if table
                .not_null_names
                .as_ref()
                .is_some_and(|names| names.values().any(|n| table.checks.contains_key(n)))
            {
                return Err(limit("duplicate stored constraint name"));
            }
            let mut names = BTreeSet::new();
            for column in &table.columns {
                if self.enum_types().base.check_column(column.ty).is_err()
                    || super::ranges::multirange::storage::unsupported(column.ty)
                    || !self.enum_type_valid(column.ty)
                    || !column.ty.valid_numeric_modifier()
                    || column.name.is_empty()
                    || column.name.contains('\0')
                    || !names.insert(&column.name)
                    || matches!(
                        column.ty,
                        Type::Unknown
                            | Type::Record
                            | Type::Void
                            | Type::Cstring
                            | Type::AnyArray
                            | Type::AnyRange
                            | Type::Any
                            | Type::AnyCompatible
                            | Type::AnyCompatibleArray
                            | Type::AnyCompatibleRange
                            | Type::AnyMultiRange
                            | Type::AnyCompatibleMultiRange
                            | Type::AnyElement
                            | Type::AnyEnum
                    )
                    || matches!(column.ty, Type::Array(super::array::Element::Varchar(Some(n))) if n == 0 || n > super::varchar::MAX_LENGTH)
                    || matches!(column.ty, Type::Varchar(Some(n)) if n == 0 || n > super::varchar::MAX_LENGTH)
                    || matches!(column.ty, Type::Timestamp(Some(precision)) | Type::Timestamptz(Some(precision)) if precision > 6)
                    || column.qualifier.as_ref() != Some(name)
                {
                    return Err(limit("invalid stored column"));
                }
            }
            for (index, default) in &table.defaults {
                bytes += default.bytes();
                if bytes > MAX_CATALOG_BYTES {
                    return Err(limit("stored catalog exceeds memory budget"));
                }
                if default
                    .generation
                    .as_ref()
                    .is_some_and(Generation::identity)
                    && (!table.not_null.contains(index)
                        || default
                            .sequence_id()
                            .and_then(|id| self.sequence_owners.get(&id))
                            .is_none_or(|o| &o.table != name || o.column != *index))
                {
                    return Err(limit("invalid stored identity ownership"));
                }
                default.validate_enums(self.enum_types())?;
                default.bound(table.columns[*index].ty)?;
                if default
                    .sequence_id()
                    .is_some_and(|id| self.sequence(id).is_none())
                {
                    return Err(limit("stored column default references missing sequence"));
                }
            }
            if !table.defaults.values().any(|d| d.generation.is_some())
                && !table.columns.iter().any(|column| {
                    matches!(
                        column.ty,
                        Type::Enum(_)
                            | Type::Composite(_)
                            | Type::Array(super::array::Element::Enum(..))
                    )
                })
                && !table.constraint_oids.values().any(|id| id.unvalidated)
                && table
                    .rows
                    .validation_matches(&table.columns, &table.not_null, &table.checks)
            {
                bytes = bytes
                    .checked_add(table.rows.bytes())
                    .filter(|bytes| *bytes <= MAX_CATALOG_BYTES)
                    .ok_or_else(|| limit("stored catalog exceeds memory budget"))?;
                continue;
            }
            for row in &table.rows {
                if row.len() != table.columns.len() {
                    return Err(limit("invalid stored row width"));
                }
                if table.not_null.iter().any(|index| {
                    row[*index] == Value::Null && table.unvalidated_not_null(*index).is_none()
                }) {
                    return Err(limit("stored row violates NOT NULL constraint"));
                }
                for (value, column) in row.iter().zip(&table.columns) {
                    if let Type::Domain(d) = column.ty {
                        d.check_registered(value, Some(self.enum_types()))?;
                    }
                    if matches!(column.ty, Type::Array(_)) {
                        super::domains::check_container(column.ty, value, self.enum_types())?;
                    }
                    let valid =
                        match (value, column.ty.domain_base()) {
                            (
                                Value::Array(array),
                                Type::Array(
                                    element @ (super::array::Element::Composite(id, _)
                                    | super::array::Element::Domain(
                                        super::domains::Domain::UserComposite(_, id),
                                    )),
                                ),
                            ) => {
                                self.enum_types().valid_domain(column.ty)
                                    && super::array::valid(array, element)
                                    && self.enum_types().base.composites.get(&id).is_some_and(
                                        |desc| {
                                            array.values.iter().all(|value| match value {
                                                Value::Null => true,
                                                Value::Record(record) => {
                                                    record.matches_descriptor(desc)
                                                }
                                                _ => false,
                                            })
                                        },
                                    )
                            }
                            (Value::Record(record), Type::Composite(id)) => self
                                .enum_types()
                                .base
                                .composites
                                .get(&id)
                                .is_some_and(|desc| record.matches_descriptor(desc)),
                            (value, ty @ Type::Base(_)) => {
                                let physical = match self.enum_types().base.layout(ty)? {
                                    super::base::Layout::VariableBool => Type::Bool,
                                    super::base::Layout::Text
                                    | super::base::Layout::Varchar
                                    | super::base::Layout::Widget
                                    | super::base::Layout::Int44 => Type::Text,
                                    super::base::Layout::Int4 => Type::Int4,
                                    super::base::Layout::Int8 => Type::Int8,
                                };
                                stored_value_valid(value, physical)
                            }
                            _ => {
                                stored_value_valid(value, column.ty)
                                    && super::enums::valid_members(value, self.enum_types())
                            }
                        };
                    if !valid {
                        return Err(limit("stored value does not match column type"));
                    }
                    bytes += value.bytes();
                    if bytes > MAX_CATALOG_BYTES {
                        return Err(limit("stored catalog exceeds memory budget"));
                    }
                }
                generated.validate(row)?;
                checks::enforce(&check_plan, row, name)?;
            }
            table
                .rows
                .record_validation(&table.columns, &table.not_null, &table.checks);
        }
        foreign_key::validate_metadata(self)?;
        self.validate_relation_state()?;
        self.validate_estimates()?;
        self.validate_index_nodes()?;
        self.validate_statistics()?;
        let _ = self.default_ids()?;
        if bytes > MAX_CATALOG_BYTES {
            return Err(limit("stored catalog exceeds memory budget"));
        }
        Ok(())
    }
}

pub(super) fn stored_value_valid(value: &Value, ty: Type) -> bool {
    match (value, ty) {
        (Value::Text(expr), Type::PgNodeTree) => !expr.is_empty() && !expr.contains('\0'),
        (Value::GeneratedExpression(pair), Type::PgNodeTree) => [&pair.0, &pair.1]
            .iter()
            .all(|s| !s.is_empty() && !s.contains('\0')),
        (Value::Null, _)
        | (Value::Bool(_), Type::Bool)
        | (Value::Byte(_), Type::Char)
        | (Value::Procedure(_), Type::Regproc)
        | (Value::Relation(_), Type::Regclass)
        | (Value::Namespace(_), Type::Regnamespace)
        | (Value::TypeOid(_), Type::Regtype)
        | (Value::Integer(_), Type::Int8)
        | (Value::Float4(_), Type::Float4)
        | (Value::Float8(_), Type::Float8)
        | (Value::PgLsn(_), Type::PgLsn)
        | (Value::Uuid(_), Type::Uuid)
        | (Value::Int4Range(_), Type::Int4Range)
        | (Value::Int4MultiRange(_), Type::Int4MultiRange)
        | (Value::Bytes(_), Type::Bytea) => true,
        (Value::Registered(k, _), Type::Registered(other)) => *k == other,
        (v, Type::Domain(d)) => stored_value_valid(v, d.base()) && d.check(v).is_ok(),
        (Value::Hstore(id, value), Type::Hstore(oid)) => *id == oid && value.valid(),
        (Value::Enum(value), Type::Enum(oid)) => {
            value.oid == oid && value.label.len() < 64 && !value.label.contains('\0')
        }
        (Value::Range(v), Type::Range(kind)) => v.kind == kind,
        (Value::MultiRange(parts), Type::MultiRange(kind)) => {
            super::ranges::multirange::storage::valid(parts, kind.range())
        }
        (Value::Tid(..), super::tid::TYPE) => true,
        (Value::Timetz(v), Type::Timetz(p)) => v.valid(p),
        (Value::Scalar(super::discovery::Kind::Interval, s), Type::IntervalModified(m)) => {
            super::discovery::Kind::Interval.parse(s, m).as_ref() == Ok(value)
        }
        (Value::Scalar(super::discovery::Kind::Time, s), Type::TimeModified(p)) => {
            super::discovery::Kind::Time.parse(s, i32::from(p)).as_ref() == Ok(value)
        }
        (Value::Scalar(k, s), Type::Scalar(t)) => *k == t && k.parse(s, -1).as_ref() == Ok(value),
        (Value::Bits(s), ty) => super::bits::valid(s, ty),
        (Value::Numeric(v), ty) if ty.is_numeric() => v.valid_for(ty),
        (Value::Halfvec(v), Type::Halfvec(dim)) => {
            v.valid() && v.check_dimensions(dim.dimensions).is_ok()
        }
        (Value::Vector(v), Type::Vector(dim)) => {
            v.valid() && v.check_dimensions(dim.dimensions).is_ok()
        }
        (Value::TsVector(v), Type::TsVector) => v.valid(),
        (Value::TsQuery(v), Type::TsQuery) => v.valid(),
        (Value::Integer(n), Type::Int4 | Type::Base(_)) => i32::try_from(*n).is_ok(),
        (Value::Integer(n), Type::Int2) => i16::try_from(*n).is_ok(),
        (Value::Integer(n), Type::Oid) => u32::try_from(*n).is_ok(),
        (Value::Timestamp(value), Type::Timestamp(precision)) => {
            super::timestamp::valid(*value)
                && super::timestamp::round(*value, precision).is_ok_and(|rounded| rounded == *value)
        }
        (Value::Timestamptz(value), Type::Timestamptz(precision)) => {
            super::timestamptz::valid(*value)
                && super::timestamptz::round(*value, precision)
                    .is_ok_and(|rounded| rounded == *value)
        }
        (Value::Text(text), Type::TxidSnapshot) => {
            super::txid::input(text).is_ok_and(|s| s == *text)
        }
        (Value::Text(text), Type::RefCursor) => {
            text.len() <= 1024 * 1024 && !text.contains(char::from(0))
        }
        (Value::Text(text), Type::AclItem) => super::acl_functions::valid_item(text),
        (Value::Text(text), Type::AclArray) => privileges::valid_acl(text),
        (Value::RawText(b), Type::Text) => {
            super::regress_module::configured()
                && (b.contains(&0) || std::str::from_utf8(b).is_err())
        }
        (Value::Text(text), Type::Text | Type::Collated(_)) => !text.contains('\0'),
        (Value::Scalar(super::discovery::Kind::Bpchar, s), Type::Character(width)) => {
            !s.contains('\0') && s.chars().count() == width as usize
        }
        (Value::Text(text), Type::Varchar(length)) => super::varchar::valid(text, length),
        (Value::Text(text), Type::Name) => text.len() < 64 && !text.contains('\0'),
        (Value::Inet(value), Type::Inet) => value.valid(),
        (Value::Json(text), Type::Json) => super::json::validate(text).is_ok(),
        (Value::Jsonb(value), Type::Jsonb) => super::jsonb::valid(value),
        (Value::Date(value), Type::Date) => super::date::valid(*value),
        (Value::Array(_), Type::Array(super::array::Element::Composite(..))) => false,
        (Value::Array(value), Type::Array(element)) => super::array::valid(value, element),
        _ => false,
    }
}
pub struct Output {
    pub is_query: bool,
    pub relations: super::regclass::RelationNames,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
    pub tag: String,
}
impl Output {
    pub(super) fn command(tag: impl Into<String>) -> Self {
        Self {
            is_query: false,
            relations: Default::default(),
            columns: vec![],
            rows: vec![],
            tag: tag.into(),
        }
    }
}
fn limit(message: &str) -> SqlError {
    SqlError::new("54000", message)
}
fn table<'a>(catalog: &'a Catalog, name: &RelationName) -> Result<&'a Table> {
    table_with_path(catalog, name, super::SearchPath::Public)
}

fn table_with_path<'a>(
    catalog: &'a Catalog,
    name: &RelationName,
    path: super::SearchPath,
) -> Result<&'a Table> {
    let table = lookup_table(catalog, name, path)?;
    if name.catalog_visible() {
        if let Some((index, _)) = super::regclass::oid_index(&name.name) {
            column_catalogs::oid_key(table, index)?;
        }
    }
    Ok(table)
}

fn lookup_table<'a>(
    catalog: &'a Catalog,
    name: &RelationName,
    path: super::SearchPath,
) -> Result<&'a Table> {
    if let Some(entry) = name
        .schema
        .as_ref()
        .and_then(|s| {
            catalog
                .namespaces
                .scoped
                .get(&format!("{s}\0{}", name.name))
                .or_else(|| catalog.namespaces.scoped.get(s))
        })
        .filter(|entry| entry.name == name.name)
    {
        return Ok(&entry.table);
    }
    if name.catalog_visible() {
        if let Some(result) = catalog.column_catalogs.get(&name.name, catalog) {
            return result;
        }
    }
    if name.catalog_visible() && name.name == "pg_class" {
        return Ok(catalog
            .class_catalog
            .get_or_init(|| Box::new(system_catalogs::classes(catalog))));
    }
    if name.catalog_visible()
        && name.name == "pg_aggregate"
        && !catalog.routines.aggregates.is_empty()
    {
        return Ok(catalog
            .aggregate_table
            .get_or_init(|| Box::new(catalog.user_aggregate_table())));
    }
    if name.catalog_visible() && name.name == "pg_proc" {
        return Ok(catalog
            .routine_catalog
            .get_or_init(|| Box::new(catalog.routine_table())));
    }
    if name.catalog_visible() && name.name == "pg_description" {
        if catalog.relation_comments.is_empty()
            && catalog.object_comments().next().is_none()
            && !catalog.enum_types().has_extension_catalog()
        {
            return Ok(system_catalogs::table("pg_description").expect("registered static catalog"));
        }
        return Ok(catalog
            .description_catalog
            .get_or_init(|| Box::new(catalog.descriptions())));
    }
    if name.catalog_visible() && name.name == "pg_extension" {
        if !catalog.enum_types().has_extension_catalog() {
            return Ok(system_catalogs::table("pg_extension").expect("registered static catalog"));
        }
        return Ok(catalog
            .extension_catalog
            .get_or_init(|| Box::new(system_catalogs::extensions(catalog.enum_types()))));
    }
    if name.catalog_visible() && name.name == "pg_namespace" {
        return Ok(catalog
            .namespace_catalog
            .get_or_init(|| Box::new(catalog.namespaces.table())));
    }
    if name.catalog_visible()
        && name.name == "pg_range"
        && catalog
            .enum_types()
            .definitions
            .values()
            .any(|def| def.range.is_some())
    {
        return Ok(catalog
            .range_catalog
            .get_or_init(|| Box::new(system_catalogs::with_ranges(catalog.enum_types()))));
    }
    if name.catalog_visible() && name.name == "pg_enum" {
        if catalog
            .enum_types()
            .definitions
            .values()
            .any(|d| d.labels.len() != d.label_oids.len())
        {
            return Err(SqlError::new(
                "0A000",
                "legacy enum labels have no catalog OIDs",
            ));
        }
        return Ok(catalog
            .enum_label_catalog
            .get_or_init(|| Box::new(system_catalogs::enum_labels(catalog.enum_types()))));
    }
    if name.catalog_visible()
        && name.name == "pg_type"
        && (catalog.enum_types().hstore.is_some()
            || !catalog.enum_types().definitions.is_empty()
            || !catalog.enum_types().base.row_types.is_empty()
            || catalog.enum_types().vector != super::vector_catalog::State::Absent)
    {
        return Ok(catalog
            .enum_type_catalog
            .get_or_init(|| Box::new(system_catalogs::with_enums(catalog))));
    }
    if let Some(table) = name
        .catalog_visible()
        .then(|| system_catalogs::table(&name.name))
        .flatten()
    {
        return Ok(table);
    }
    if path.public_visible(name.schema.as_deref()) {
        if let Some(error) = catalog.foreign.missing_handler(&name.name) {
            return Err(error);
        }
    }
    if path.public_visible(name.schema.as_deref()) && catalog.sequences.contains_key(&name.name) {
        return Err(SqlError::new(
            "0A000",
            "reading or modifying sequence values is not supported",
        ));
    }
    if path.public_visible(name.schema.as_deref()) && catalog.views.contains_key(&name.name) {
        return Err(SqlError::new(
            "0A000",
            "view read expansion is not implemented",
        ));
    }
    path.public_visible(name.schema.as_deref())
        .then(|| catalog.tables.get(&name.name))
        .flatten()
        .ok_or_else(|| {
            let mut error = SqlError::new("42P01", format!("relation \"{name}\" does not exist"));
            error.position = name.position;
            error
        })
}
fn clip_identifier(value: &str, available: usize) -> &str {
    let mut end = value.len().min(available);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

fn generated_object_name(table: &str, column: &str, label: &str) -> String {
    let available = 63 - label.len() - 2;
    let (mut left, mut right) = (table.len(), column.len());
    while left + right > available {
        if left > right {
            left -= 1;
        } else {
            right -= 1;
        }
    }
    format!(
        "{}_{}_{}",
        clip_identifier(table, left),
        clip_identifier(column, right),
        label
    )
}

fn require_writable(name: &RelationName) -> Result<()> {
    name.require_public_write()?;
    if system_catalogs::is_reserved(&name.name) {
        return Err(SqlError::new(
            "0A000",
            format!("system catalog \"{name}\" is read-only; catalog shadowing is not supported"),
        ));
    }
    Ok(())
}
fn require_writable_with_path(
    name: &RelationName,
    path: super::SearchPath,
    missing_kind: &str,
) -> Result<()> {
    if name.schema.is_none()
        && path == super::SearchPath::Empty
        && !system_catalogs::is_reserved(&name.name)
    {
        return Err(SqlError::new(
            "42P01",
            format!("{missing_kind} \"{name}\" does not exist"),
        ));
    }
    require_writable(name)
}

#[cfg(test)]
pub fn execute(statement: Statement, catalog: &mut Catalog) -> Result<Output> {
    execute_with_context(statement, catalog, EvaluationContext::default())
}

pub fn execute_with_context(
    statement: Statement,
    catalog: &mut Catalog,
    context: EvaluationContext,
) -> Result<Output> {
    execute_with_notices(statement, catalog, context, &mut Vec::new())
}

pub(super) fn execute_with_notices(
    statement: Statement,
    catalog: &mut Catalog,
    context: EvaluationContext,
    notices: &mut Vec<crate::sql::Notice>,
) -> Result<Output> {
    execute_using(statement, catalog, context, notices, None)
}
pub(super) fn execute_using(
    mut statement: Statement,
    catalog: &mut Catalog,
    context: EvaluationContext,
    notices: &mut Vec<crate::sql::Notice>,
    source: Option<&Catalog>,
) -> Result<Output> {
    if let Statement::Create(name, _, checks, options) = &statement
        && !checks.is_empty()
        && !(options.if_not_exists && catalog.relation_oids.contains_key(&name.name))
    {
        let types = catalog.parser_types(context.role_oid, false)?;
        let mut ids = BTreeSet::new();
        for check in checks {
            ids.extend(checks::row_casts(&check.sql, &types)?);
        }
        ids.retain(|id| !types.base.composites.contains_key(id));
        if !ids.is_empty() {
            let mut staged = catalog.clone();
            for id in ids {
                staged.bind_row_type(&mut Type::Composite(id))?;
            }
            let output = execute_using(statement, &mut staged, context, notices, source)?;
            *catalog = staged;
            return Ok(output);
        }
    }
    // An unresolved table type carries its relation identity until DDL binds it.
    if let Statement::Create(name, definitions, _, options) = &mut statement
        && !(options.if_not_exists && catalog.relation_oids.contains_key(&name.name))
        && definitions.iter().any(|d| {
            let unresolved = |ty: Type| matches!(ty,Type::Composite(id) if !catalog.enum_types().base.composites.contains_key(&id));
            unresolved(d.1) || matches!(d.3.as_ref().map(|expr| &expr.kind),Some(super::parser::ExprKind::Cast(_,ty,..)) if unresolved(*ty))
        })
    {
        let mut staged = catalog.clone();
        for (_, ty, _, default) in definitions {
            staged.bind_row_type(ty)?;
            if let Some(super::parser::ExprKind::Cast(_, target,..)) = default.as_mut().map(|e| &mut e.kind) {
                staged.bind_row_type(target)?;
            }
        }
        let output=execute_using(statement, &mut staged, context, notices, source)?;
        *catalog=staged;
        return Ok(output);
    }
    if let Some(actor) = context.role_oid.filter(|_| catalog.temporary.is_none()) {
        catalog.authorize_ddl(&statement, actor)?;
        let new = match &statement {
            Statement::Create(name, ..)
            | Statement::CreateSequence(name, ..)
            | Statement::CreateView(name, ..)
                if !catalog.relation_oids.contains_key(&name.name) =>
            {
                Some(name.name.clone())
            }
            _ => None,
        };
        let output = execute_from(statement, catalog, context, notices, source)?;
        if let Some(name) = new {
            catalog.own_relation(&name, actor)?;
            catalog.apply_default_grants(&name, actor);
        }
        return Ok(output);
    }
    execute_from(statement, catalog, context, notices, source)
}

pub(super) fn execute_from(
    statement: Statement,
    catalog: &mut Catalog,
    context: EvaluationContext,
    notices: &mut Vec<crate::sql::Notice>,
    source_catalog: Option<&Catalog>,
) -> Result<Output> {
    if matches!(&statement,Statement::CreateAs(name,..) if name.schema.as_deref().is_some_and(|s| !matches!(s,"public"|"pg_catalog"|"pg_temp")))
    {
        return catalog.create_scoped_as(statement, context, notices);
    }
    let mut statement = statement;
    if let (Some(public), Statement::Create(_, definitions, checks, options)) =
        (source_catalog, &mut statement)
    {
        let external = |c: &super::parser::LikeClause| c.source.schema.as_deref() == Some("public");
        if options.like.iter().any(external) {
            if !options.like.iter().all(external) {
                return Err(SqlError::new(
                    "0A000",
                    "mixed temporary and public LIKE sources are unsupported",
                ));
            }
            // Resolve the public definition before executing any local DDL.
            *definitions = table_like::columns(
                public,
                std::mem::take(definitions),
                std::mem::take(&mut options.like),
                checks,
                &mut BTreeMap::new(),
                table_like::Policies {
                    compression: &mut options.compression,
                    storage: &mut options.copied_storage,
                    local_not_null: &mut options.local_not_null,
                },
                context.search_path,
            )?;
        }
    }
    if serial::needs_expansion(&statement) {
        return serial::expand(statement, catalog, context.search_path, |step, staged| {
            execute_with_notices(step, staged, context, notices)
        });
    }
    if let Statement::Create(table, _, _, options) = &mut statement {
        if !options.keys.is_empty() {
            let specs = std::mem::take(&mut options.keys);
            let name = table.clone();
            let mut candidate = catalog.clone();
            let output = execute_from(statement, &mut candidate, context, notices, source_catalog)?;
            for spec in specs {
                table_key::add(&mut candidate, name.clone(), spec, context)?;
            }
            *catalog = candidate;
            return Ok(output);
        }
        if !options.exclusions.is_empty() {
            let specs = std::mem::take(&mut options.exclusions);
            let table = table.clone();
            let mut candidate = catalog.clone();
            let output = execute_from(statement, &mut candidate, context, notices, source_catalog)?;
            for spec in specs {
                gist::exclude(&mut candidate, table.clone(), spec, context)?;
            }
            *catalog = candidate;
            return Ok(output);
        }
    }
    super::parser::validate_enum_references(&statement, catalog.enum_types())?;
    if matches!(
        &statement,
        Statement::Drop(..)
            | Statement::CreateSequence(..)
            | Statement::DropSequence(..)
            | Statement::CreateIndex(..)
            | Statement::DropIndex(..)
            | Statement::ReindexScope(..)
            | Statement::ReindexTable(..)
            | Statement::ReindexIndex(..)
            | Statement::CreateView(..)
            | Statement::DropView(..)
            | Statement::AddKey(..)
            | Statement::AddPrimaryKey(..)
            | Statement::ChangeColumn(..)
            | Statement::DropConstraint(..)
            | Statement::NullConstraint(..)
            | Statement::SetPersistence(..)
            | Statement::ClusterMark(..)
            | Statement::ReplicaIdentity(..)
            | Statement::ColumnStorage(..)
            | Statement::AlterNotNull(..)
            | Statement::AlterDefault(..)
    ) {
        catalog.class_catalog.take();
        catalog.column_catalogs = Default::default();
    }
    if matches!(&statement, Statement::Create(name, ..) | Statement::CreateAs(name, ..) | Statement::CreateSequence(name, ..) | Statement::CreateEnum(name, ..) | Statement::CreateRange(name,..)
        if name.schema.is_none() && context.search_path == super::SearchPath::Empty)
    {
        return Err(SqlError::new(
            "3F000",
            "no schema has been selected to create in",
        ));
    }
    if matches!(&statement, Statement::AlterDefault(name, ..) | Statement::AddCheck(name,..) | Statement::AddPrimaryKey(name, ..) | Statement::DropConstraint(name, ..) if catalog.has_children(&name.name) && !(catalog.partitioned(&name.name) && matches!(&statement,Statement::AddPrimaryKey(_,_,_,true) | Statement::AddCheck(..) | Statement::DropConstraint(..))))
    {
        return Err(SqlError::new(
            "0A000",
            "altering inherited constraints and defaults is not supported",
        ));
    }
    match statement {
        Statement::CreateView(name, query, columns, replace, options) => {
            catalog.create_view(name, query, columns, replace, options, context.into())?;
            Ok(Output::command("CREATE VIEW"))
        }
        Statement::Materialized(name, cmd) => catalog.materialize(name, cmd, context),
        Statement::DropView(name, cascade) => {
            catalog.drop_view(name, context.search_path, cascade, notices)?;
            Ok(Output::command("DROP VIEW"))
        }
        Statement::CommentRelation(name, column, comment) => {
            catalog.comment_relation(name, column, comment, context.search_path, false)?;
            Ok(Output::command("COMMENT"))
        }
        Statement::CommentStatistics(name, text) => catalog.comment_statistics(name, text, context),
        Statement::CommentConstraint(name, label, text) => {
            require_writable_with_path(&name, context.search_path, "relation")?;
            table_with_path(catalog, &name, context.search_path)?;
            let mut staged = catalog.clone();
            let id = staged
                .tables
                .get_mut(&name.name)
                .and_then(|t| t.constraint_oids.get_mut(&label))
                .ok_or_else(|| {
                    SqlError::new(
                        "42704",
                        format!("constraint \"{label}\" for table \"{name}\" does not exist"),
                    )
                })?;
            id.comment = text;
            staged.description_catalog.take();
            staged.validate()?;
            *catalog = staged;
            Ok(Output::command("COMMENT"))
        }
        Statement::CommentIndex(name, comment) => {
            require_writable_with_path(&name, context.search_path, "relation")?;
            let identity = catalog.relation_identity(&name)?;
            if identity.kind != relation_identity::RelationKind::Index {
                return Err(SqlError::new(
                    "42809",
                    format!("\"{}\" is not an index", name.name),
                ));
            }
            catalog.set_comment(identity.oid, 0, comment)?;
            Ok(Output::command("COMMENT"))
        }
        Statement::CommentView(name, comment) => {
            catalog.comment_relation(name, None, comment, context.search_path, true)?;
            Ok(Output::command("COMMENT"))
        }
        Statement::CreateTrigger(name, relation, column, when, function) => {
            triggers::create(
                catalog,
                name,
                relation,
                column,
                when,
                function,
                context.search_path,
            )?;
            Ok(Output::command("CREATE TRIGGER"))
        }
        Statement::Collation(name, locale) => {
            let mut candidate = catalog.clone();
            let aliases = &mut candidate
                .enums
                .get_or_insert_with(Default::default)
                .collations;
            let tag = if let Some(locale) = locale {
                if aliases.insert(name.clone(), locale).is_some() {
                    return Err(SqlError::new(
                        "42710",
                        format!("collation \"{name}\" already exists"),
                    ));
                }
                "CREATE COLLATION"
            } else {
                if aliases.remove(&name).is_none() {
                    return Err(SqlError::new(
                        "42704",
                        format!("collation \"{name}\" does not exist"),
                    ));
                }
                "DROP COLLATION"
            };
            candidate.validate()?;
            *catalog = candidate;
            Ok(Output::command(tag))
        }
        Statement::WriteRule(name, relation, rule) => rules::change(
            catalog,
            relation,
            name,
            rule.map(|r| *r),
            context.search_path,
        ),
        Statement::DropTrigger(name, relation) => {
            triggers::drop_trigger(catalog, name, relation, context.search_path)?;
            Ok(Output::command("DROP TRIGGER"))
        }
        Statement::Statistics(name, def) => catalog.statistics_ddl(name, def.map(|d| *d), context),
        Statement::CreateHashClass(name, input, function, strategy) => {
            catalog.create_hash_class(name, input, function, strategy, context.search_path)?;
            Ok(Output::command("CREATE OPERATOR CLASS"))
        }
        Statement::CreateFunction(name, body, replace) => {
            let procedure = body.sql.as_ref().is_some_and(|s| s.procedure);
            catalog.create_function(name, body, replace, context)?;
            Ok(Output::command(if procedure {
                "CREATE PROCEDURE"
            } else {
                "CREATE FUNCTION"
            }))
        }
        Statement::AggregateDdl(ddl) => catalog.aggregate_ddl(*ddl, context.search_path),
        statement @ Statement::Call(..) => {
            procedures::execute(statement, catalog, context, notices)
        }
        Statement::DropRoutine(kind, functions) => {
            let mut staged = catalog.clone();
            for target in functions {
                staged.drop_routine_signature(
                    target.name,
                    target.inputs.as_deref(),
                    context.search_path,
                    kind,
                    target.include_outputs,
                )?;
            }
            *catalog = staged;
            Ok(Output::command(kind.drop_tag()))
        }
        Statement::CommentExtension(name, comment) => {
            catalog.comment_extension(&name, comment)?;
            Ok(Output::command("COMMENT"))
        }
        Statement::CreateExtension(name, schema, if_not_exists) => {
            catalog.create_extension(
                &name,
                schema.as_deref(),
                if_not_exists,
                context.search_path,
            )?;
            Ok(Output::command("CREATE EXTENSION"))
        }
        Statement::CreateTablespace(name, location) => {
            let mut candidate = catalog.clone();
            candidate
                .spaces
                .create(name, location, context.allow_in_place_tablespaces)?;
            candidate.validate()?;
            catalog.spaces = candidate.spaces;
            catalog.column_catalogs = Default::default();
            Ok(Output::command("CREATE TABLESPACE"))
        }
        Statement::DropTablespace(name) => {
            if let Ok(Some(id)) = catalog.spaces.resolve(Some(&name)) {
                if catalog.databases.values().any(|db| db.space == Some(id)) {
                    return Err(SqlError::new(
                        "55000",
                        format!("tablespace \"{name}\" is not empty"),
                    ));
                }
            }
            catalog.spaces.drop_space(&name, &catalog.tables)?;
            catalog.column_catalogs = Default::default();
            Ok(Output::command("DROP TABLESPACE"))
        }
        Statement::LoginEvent(command, user) => {
            catalog.login_event(command, &user, context.search_path)
        }
        Statement::GrantSelect(name, columns, grant, public, user) => {
            catalog.grant_select(name, columns, grant, public, &user)?;
            Ok(Output::command(if grant { "GRANT" } else { "REVOKE" }))
        }
        Statement::SchemaGrant(name, privileges, grant) => {
            let mut candidate = catalog.clone();
            candidate.namespaces.grant(name, privileges, grant)?;
            candidate.validate()?;
            catalog.namespaces = candidate.namespaces;
            Ok(Output::command(if grant { "GRANT" } else { "REVOKE" }))
        }
        Statement::Administration(command, user) => {
            catalog.administer(command, &user, context, notices)
        }
        Statement::CreateSchema(name) => {
            let mut candidate = catalog.clone();
            if let Some(actor) = context.role_oid.filter(|id| *id != 10) {
                candidate.schema_owner(
                    &name,
                    catalog.effective_role(Some(actor))?.0,
                    actor,
                    true,
                )?;
            } else {
                candidate.namespaces.create(name)?;
            }
            candidate.validate()?;
            catalog.namespaces = candidate.namespaces;
            catalog.namespace_catalog.take();
            Ok(Output::command("CREATE SCHEMA"))
        }
        Statement::ChangeEnum(name, change) => {
            let tag = if matches!(change, super::parser::EnumChange::Drop) {
                "DROP TYPE"
            } else {
                "ALTER TYPE"
            };
            let mut staged = catalog.clone();
            staged.change_enum(name, change, context.search_path)?;
            *catalog = staged;
            Ok(Output::command(tag))
        }
        Statement::AddEnumValue(change) => {
            catalog.add_enum_value(change, context.search_path, notices)?;
            Ok(Output::command("ALTER TYPE"))
        }
        Statement::CastDdl(ddl) => catalog.cast_ddl(*ddl, context, notices),
        Statement::CreateEnum(name, labels) => {
            catalog.create_owned_type(name, labels, None, context.role_oid)?;
            Ok(Output::command("CREATE TYPE"))
        }
        Statement::CreateRange(name, spec) => {
            let companion = spec.companion.clone();
            let definition = spec.resolve(catalog, context.search_path)?;
            catalog.create_owned_type(
                name,
                vec![],
                Some((definition, companion)),
                context.role_oid,
            )?;
            Ok(Output::command("CREATE TYPE"))
        }
        Statement::Savepoint(_)
        | Statement::Release(_)
        | Statement::RollbackTo(_)
        | Statement::Begin(..)
        | Statement::PrepareTransaction
        | Statement::Commit
        | Statement::Rollback
        | Statement::Cursor(_)
        | Statement::Load(_)
        | Statement::Notify(_)
        | Statement::Checkpoint
        | Statement::Setting(_) => Err(SqlError::new(
            "0A000",
            "transaction control requires a session",
        )),
        Statement::LockTable(..) => Err(SqlError::new(
            "25P01",
            "LOCK TABLE can only be used in transaction blocks",
        )),
        Statement::DetachPartition(parent, child) => {
            catalog.detach_partition(parent, child, context)
        }
        Statement::AttachPartition(parent, child, value) => {
            catalog.attach_partition(parent, child, value, context)
        }
        Statement::AttachIndex(parent, child) => catalog.attach_index(parent, child, context),
        Statement::IndexColumn(name, action) => {
            use crate::sql::parser::IndexColumnAction;
            match action {
                IndexColumnAction::Statistics { position, target } => {
                    index_attribute::statistics(catalog, name, position, target, context)
                }
                IndexColumnAction::SetOptions => {
                    index_attribute::reject_set_options(catalog, name, context)
                }
            }
        }
        Statement::GinOptions(name, options) => catalog.alter_gin(name, options, context),
        Statement::HashMaintenance(name, None) => {
            catalog.reindex_index(name, false, context, notices)
        }
        Statement::HashMaintenance(name, fillfactor) => {
            gin_array::maintain(catalog, name, fillfactor, context)
        }
        Statement::Rewrite(name, index) => {
            require_writable_with_path(&name, context.search_path, "relation")?;
            catalog.require_ordinary(&name.name)?;
            let mut table = table_with_path(catalog, &name, context.search_path)?.clone();
            let context = context.maintenance();
            let tag = if let Some(index) = index {
                let mut order = table
                    .ordered_indexes
                    .iter()
                    .find(|i| i.name.as_ref() == index)
                    .ok_or_else(|| SqlError::new("42704", "missing ordinary clustering index"))?
                    .clone();
                if order.predicate.is_some() {
                    return Err(SqlError::new("0A000", "cannot cluster on partial index"));
                }
                order.cluster_positions(&table, context)?;
                table.options.get_or_insert_with(Default::default).clustered = Some(index.into());
                table.rows = rows::Rows::from(
                    order
                        .positions
                        .iter()
                        .map(|i| table.rows[*i].clone())
                        .collect::<Vec<_>>(),
                );
                "CLUSTER"
            } else {
                table.rows = rows::Rows::from(table.rows.to_vec());
                "VACUUM"
            };
            table.heap = None;
            table.rebuild_with_context(context)?;
            table.estimated_rows = Some(table.rows.len());
            catalog
                .relation_estimates
                .remove(&catalog.relation_oids[&name.name]);
            catalog.tables.insert(name.name, table);
            catalog.column_catalogs = Default::default();
            catalog.class_catalog.take();
            catalog.validate()?;
            Ok(Output::command(tag))
        }
        Statement::ReindexScope(..) => Err(SqlError::new(
            "0A000",
            "scope-wide reindex requires a session",
        )),
        Statement::ReindexIndex(name) => catalog.reindex_index(name, true, context, notices),
        Statement::ReindexTable(name, concurrent, verbose) => {
            catalog.reindex_table(name, concurrent, verbose, context, notices)
        }
        statement @ (Statement::Vacuum(..) | Statement::Analyze(_)) => {
            let (target, vacuum, analyze, parallel) = match statement {
                Statement::Vacuum(target, analyze, parallel) => (target, true, analyze, parallel),
                Statement::Analyze(target) => (target, false, true, None),
                _ => unreachable!(),
            };
            if let Some(name) = &target {
                require_writable_with_path(name, context.search_path, "relation")?;
                table_with_path(catalog, name, context.search_path)?;
            }
            catalog.refresh_subclasses(target.as_ref(), context.role_oid);
            for (name, table) in &mut catalog.tables {
                let oid = catalog.relation_oids[name];
                if context.role_oid.is_some_and(|role| {
                    catalog
                        .temporary
                        .as_ref()
                        .and_then(|t| t.owners.get(&oid))
                        .copied()
                        .unwrap_or_else(|| catalog.namespaces.acls.owner_id(oid))
                        != role
                }) {
                    continue;
                }
                if target.as_ref().is_some_and(|t| &t.name != name) {
                    continue;
                }
                if vacuum {
                    vacuum::clean(table, parallel, context)?;
                }
                catalog.relation_estimates.remove(&oid);
                for index in table.index_names() {
                    catalog
                        .relation_estimates
                        .remove(&catalog.relation_oids[index]);
                }
                table.estimated_rows = Some(table.rows.len());
                if analyze {
                    for stats in catalog.statistics.values_mut().filter(|s| s.table == oid) {
                        stats.analyze(table, context)?;
                    }
                }
                if analyze && !table.rows.is_empty() {
                    let mut counts = vec![0; table.columns.len()];
                    for row in table.rows.iter() {
                        for (count, value) in counts.iter_mut().zip(row) {
                            *count += usize::from(matches!(value, Value::Null));
                        }
                    }
                    table.attribute_stats.retain(|s| s.inherited);
                    table.null_counts = Some((table.rows.len(), counts));
                    for mut index in std::mem::take(&mut table.unique_indexes) {
                        index.analyze(table)?;
                        table.unique_indexes.push(index);
                    }
                    for mut index in std::mem::take(&mut table.ordered_indexes) {
                        index.analyze(table, context.maintenance())?;
                        table.ordered_indexes.push(index);
                    }
                }
            }
            catalog.class_catalog.take();
            catalog.column_catalogs = Default::default();
            catalog.validate()?;
            if vacuum {
                catalog.compact_rows(target.as_ref());
            }
            Ok(Output::command(if vacuum { "VACUUM" } else { "ANALYZE" }))
        }
        Statement::Do(_) => Err(SqlError::new("0A000", "anonymous blocks require a session")),
        Statement::Empty => Ok(Output::command("")),
        Statement::AddForeignKey(child, name, column, parent, target, action) => foreign_key::add(
            catalog,
            child,
            name,
            column,
            (parent, target),
            action,
            context.search_path,
        ),
        Statement::ChangeColumn(name, columns, ty, only, addition) => {
            let mut staged = catalog.clone();
            for column in columns {
                change_column::execute(
                    &mut staged,
                    name.clone(),
                    column,
                    ty.clone(),
                    only,
                    context,
                )?;
            }
            if let Some(addition) = addition {
                let (new_column, new_type) = *addition;
                staged.add_column(
                    &name.name,
                    &new_column,
                    new_type,
                    only,
                    context.role_oid.unwrap_or(10),
                    notices,
                )?;
                staged.validate()?;
            }
            *catalog = staged;
            Ok(Output::command("ALTER TABLE"))
        }
        Statement::DropConstraint(name, mut constraints) => {
            if constraints.len() > 1 {
                return checks::drop_checks(catalog, name, constraints, context.search_path);
            }
            let constraint = constraints
                .pop()
                .ok_or_else(|| limit("missing constraint name"))?;
            if catalog
                .tables
                .get(&name.name)
                .is_some_and(|t| t.checks.contains_key(&constraint))
            {
                checks::drop_checks(catalog, name, vec![constraint], context.search_path)
            } else if catalog.has_children(&name.name) {
                Err(SqlError::new(
                    "0A000",
                    "altering inherited constraints and defaults is not supported",
                ))
            } else {
                primary_key::drop(catalog, name, constraint, context)
            }
        }
        Statement::AddCheck(name, constraint, sql, skip) => checks::add(
            catalog,
            name,
            constraint,
            sql,
            skip,
            context.search_path,
            notices,
        ),
        Statement::DatabaseAcl(exprs) => databases::replace_acl(catalog, *exprs, context),
        Statement::CatalogOptions(exprs) => reloptions::replace(catalog, *exprs, context),
        Statement::ColumnStorage(name, column, strategy) => {
            use super::parser::StorageStrategy;
            require_writable_with_path(&name, context.search_path, "table")?;
            let table = table_with_path(catalog, &name, context.search_path)?;
            let key = &name.name;
            let compression = matches!(strategy, StorageStrategy::Compression(..));
            if let StorageStrategy::Compression(_, materialized) = &strategy
                && catalog.materialized(key) != *materialized
            {
                return Err(SqlError::new(
                    "42809",
                    "relation kind does not match ALTER command",
                ));
            }
            if !compression
                && (catalog.has_children(key)
                    || catalog.partitioned(key)
                    || catalog.materialized(key)
                    || !table.parents.is_empty())
            {
                return Err(SqlError::new(
                    "0A000",
                    "column storage requires an ordinary heap",
                ));
            }
            let slot = table
                .columns
                .iter()
                .position(|c| c.name == column)
                .ok_or_else(|| {
                    SqlError::new(
                        "42703",
                        format!("column \"{column}\" of relation \"{key}\" does not exist"),
                    )
                })?;
            if !compression
                && !matches!(
                    table.columns[slot].ty,
                    Type::Text | Type::Varchar(_) | Type::Bytea
                )
            {
                return Err(SqlError::new(
                    "0A000",
                    "column storage requires text or bytea",
                ));
            }
            let mut staged = catalog.clone();
            let t = staged.tables.get_mut(key).unwrap();
            // Freeze the existing locations before changing the policy for new tuples.
            if !t.rows.is_empty() && t.heap.is_none() {
                t.heap = Some(Box::new(t.layout().into_owned()));
            }
            if let StorageStrategy::Compression(method, _) = strategy {
                let explicit = toast::pglz(t.columns[slot].ty, &method)?;
                if staged.has_children(key) {
                    return Err(SqlError::new(
                        "0A000",
                        "recursive compression changes are unsupported",
                    ));
                }
                let t = staged.tables.get_mut(key).unwrap();
                let opts = t.options.get_or_insert_with(Default::default);
                opts.pglz.retain(|&i| i != slot);
                if explicit {
                    opts.pglz.push(slot);
                }
                staged.column_catalogs = Default::default();
                staged.validate()?;
                *catalog = staged;
                return Ok(Output::command("ALTER TABLE"));
            }
            let opts = t
                .options
                .as_mut()
                .ok_or_else(|| limit("missing overflow relation"))?;
            opts.external.retain(|&i| i != slot);
            opts.plain.retain(|&i| i != slot);
            opts.main_slots.retain(|&i| i != slot);
            match strategy {
                StorageStrategy::Main => opts.main_slots.push(slot),
                StorageStrategy::External => opts.external.push(slot),
                StorageStrategy::Plain => opts.plain.push(slot),
                StorageStrategy::Extended => (),
                StorageStrategy::Compression(..) => unreachable!(),
            }
            staged.validate()?;
            *catalog = staged;
            Ok(Output::command("ALTER TABLE"))
        }
        Statement::SetAccessMethod(name, method, view) => {
            catalog.alter_method(name, method, view, context)
        }
        Statement::StorageOptions(name, settings, reset) => {
            require_writable_with_path(&name, context.search_path, "table")?;
            table_with_path(catalog, &name, context.search_path)?;
            reloptions::apply(catalog, &name.name, settings, reset)?;
            Ok(Output::command("ALTER TABLE"))
        }
        Statement::AddKey(name, spec) => {
            let notice = spec.using_index.as_ref().zip(spec.name.as_ref()).filter(|(old,new)|old!=new)
                .map(|(old,new)| SqlError::new("00000", format!(r#"ALTER TABLE / ADD CONSTRAINT USING INDEX will rename index "{old}" to "{new}""#)));
            let output = table_key::add(catalog, name, *spec, context)?;
            notices.extend(notice);
            Ok(output)
        }
        Statement::AddPrimaryKey(name, constraint, columns, _) => {
            primary_key::add(catalog, name, constraint, columns, context)
        }
        Statement::CreateIndex(name, table, columns, kind, concurrent, if_not_exists) => {
            if matches!(kind, crate::sql::parser::IndexKind::Rtree) {
                notices.push(SqlError::new(
                    "00000",
                    "substituting access method \"gist\" for obsolete method \"rtree\"",
                ));
            }
            let existing = name
                .as_deref()
                .filter(|n| if_not_exists && catalog.relation_name_in_use(n))
                .map(|n| scoped::unpack(n).map_or(n, |(_, local)| local).to_owned());
            let result = if concurrent
                && matches!(kind, crate::sql::parser::IndexKind::Unique { .. })
                && catalog.temporary.is_none()
                && !catalog.partitioned(&table.name)
            {
                index::create_one(catalog, name, table, columns, kind, context, true)
            } else if matches!(&kind, crate::sql::parser::IndexKind::Ordinary{expressions,..} if !expressions.is_empty())
            {
                let key = catalog.index_name(&table, name.as_deref(), &columns, &kind)?;
                let mut staged = catalog.clone();
                let result = index::create(&mut staged, name, table, columns, kind, context);
                if result.is_ok() {
                    index_effects::run(&mut staged, &key, false, context, notices)?;
                    *catalog = staged;
                }
                result
            } else {
                index::create(catalog, name, table, columns, kind, context)
            };
            match (result, existing) {
                (Err(error), Some(existing)) if error.code == "42P07" => {
                    notices.push(SqlError::new(
                        "42P07",
                        format!("relation \"{existing}\" already exists, skipping"),
                    ));
                    Ok(Output::command("CREATE INDEX"))
                }
                (result, _) => result,
            }
        }
        Statement::DropIndex(names, _) => {
            let mut staged = catalog.clone();
            for name in names {
                index::drop(&mut staged, name, context)?;
            }
            *catalog = staged;
            Ok(Output::command("DROP INDEX"))
        }
        Statement::NullConstraint(name, label, column) => {
            alter_not_null::validate(catalog, name, label, column, context.search_path)
        }
        Statement::SetPersistence(name, unlogged) => {
            require_writable_with_path(&name, context.search_path, "table")?;
            table_with_path(catalog, &name, context.search_path)?;
            if catalog.partitioned(&name.name) {
                let action = if unlogged {
                    "SET UNLOGGED"
                } else {
                    "SET LOGGED"
                };
                return Err(SqlError::new(
                    "42809",
                    format!(
                        "ALTER action {action} cannot be performed on relation \"{}\"",
                        name.name
                    ),
                )
                .detail("This operation is not supported for partitioned tables."));
            }
            Err(SqlError::new(
                "0A000",
                "changing heap persistence is not supported",
            ))
        }
        Statement::ClusterMark(name, index) => cluster::alter(catalog, name, index),
        Statement::ReplicaIdentity(name, identity) => replica::alter(catalog, name, identity),
        Statement::AlterNotNull(name, column, set, only) => {
            alter_not_null::execute(catalog, name, column, set, only, context.search_path)
        }
        Statement::AlterDefault(name, column, default) => {
            alter_default::execute(catalog, name, column, default, context.into())
        }
        Statement::AlterSequenceOwner(name, owner) => {
            catalog.alter_sequence_owner(name, owner, context.search_path)
        }
        statement @ (Statement::Create(..) | Statement::CreateAs(..)) => {
            let mut explain_data = None;
            let mut hash_ops = Vec::new();
            let mut row_key = None;
            let mut list_key = false;
            let mut list_divisor = None;
            let mut list_lower = false;
            let mut text_bound = None;
            let mut list_bound = false;
            let mut bound_value_position = None;
            let mut bound_position = None;
            let mut bound_positions = Vec::new();
            let mut default_bound = false;
            let mut range_bound = None;
            let mut tuple_bound = None;
            let mut range_offsets = BTreeMap::new();
            let mut hash_bound = None;
            let mut range_keys = Vec::new();
            let mut key_positions = Vec::new();
            let mut key_collations = BTreeMap::new();
            let mut key_classes = BTreeMap::new();
            let mut key_calls = Vec::new();
            let mut unlogged = false;
            let storage;
            let method;
            let mut base_modifiers = Vec::new();
            let mut compression = Vec::new();
            let mut copied_storage = Vec::new();
            let mut local_not_null = Vec::new();
            let mut copied_defaults = BTreeMap::new();
            let mut local_required = BTreeSet::new();
            let mut local_columns = BTreeSet::new();
            let mut inherited_checks = BTreeSet::new();
            let mut generation = BTreeMap::new();
            let mut sequences = BTreeMap::new();
            let (name, definitions, check_definitions, source, parents, tablespace) =
                match statement {
                    Statement::Create(name, definitions, mut checks, mut options) => {
                        catalog.normalize_bound(&name.name, &mut options)?;
                        bound_value_position = options.bound_value_position;
                        bound_position = options.bound_position;
                        bound_positions = options.bound_positions;
                        if definitions.iter().any(|d| matches!(d.1, Type::AclItem)) {
                            return Err(SqlError::new("0A000", "unsupported complex table column"));
                        }
                        hash_ops = options.hash_ops;
                        range_bound = options.range_bound;
                        tuple_bound = options.tuple_bound;
                        range_offsets = options.range_offsets;
                        row_key = options.row_key;
                        if options.row_bound
                            && options
                                .parents
                                .first()
                                .is_none_or(|p| !catalog.partitions.row_keys.contains_key(&p.name))
                        {
                            return Err(SqlError::new(
                                "42804",
                                "partition bound requires a row key",
                            ));
                        }
                        list_key = options.list_key;
                        list_divisor = options.list_divisor;
                        list_lower = options.list_lower;
                        text_bound = options.text_bound;
                        list_bound = options.list_bound;
                        default_bound = options.default_bound;
                        hash_bound = options.hash_bound;
                        if options.if_not_exists && catalog.relation_oids.contains_key(&name.name) {
                            name.require_public_write()?;
                            notices.push(SqlError::new(
                                "42P07",
                                format!("relation \"{}\" already exists, skipping", name.name),
                            ));
                            return Ok(Output::command("CREATE TABLE"));
                        }
                        range_keys = options.range_keys;
                        key_positions = options.key_positions;
                        key_collations = options.key_collations;
                        key_classes = options.key_classes;
                        key_calls = options.key_calls;
                        unlogged = options.unlogged;
                        method = options.method;
                        storage = options.reloptions;
                        base_modifiers = options.base_modifiers;
                        compression = options.compression;
                        copied_storage = options.copied_storage;
                        local_not_null = options.local_not_null;
                        generation = options.generated;
                        sequences = options.sequences;
                        let definitions = table_like::columns(
                            catalog,
                            definitions,
                            options.like,
                            &mut checks,
                            &mut copied_defaults,
                            table_like::Policies {
                                compression: &mut compression,
                                storage: &mut copied_storage,
                                local_not_null: &mut local_not_null,
                            },
                            context.search_path,
                        )?;
                        if !options.parents.is_empty() {
                            local_columns.extend(definitions.iter().map(|d| d.0.clone()));
                            local_required.extend(
                                definitions
                                    .iter()
                                    .filter(|d| d.2.is_some())
                                    .map(|d| d.0.clone()),
                            );
                        }
                        let tablespace = catalog.spaces.resolve(options.space.as_deref())?;
                        if !default_bound
                            && range_bound.is_none()
                            && hash_bound.is_none()
                            && tuple_bound.is_none()
                            && text_bound.is_none()
                            && let Some(parent) = options
                                .parents
                                .iter()
                                .find(|p| catalog.partitioned(&p.name))
                        {
                            return Err(SqlError::new(
                                "42809",
                                format!(
                                    r#"cannot inherit from partitioned table "{}""#,
                                    parent.name
                                ),
                            ));
                        }
                        let (mut definitions, parents) = inheritance::columns(
                            catalog,
                            definitions,
                            options.parents,
                            &mut compression,
                            context.search_path,
                            notices,
                        )?;
                        for (column, opts) in options.partition_columns {
                            let def = definitions.iter_mut().find(|d| d.0 == column).ok_or_else(
                                || {
                                    SqlError::new(
                                        "42703",
                                        format!(r#"column "{column}" does not exist"#),
                                    )
                                },
                            )?;
                            if let Some(locale) = opts.collation
                                && !(def.1 == Type::Collated(locale) || def.1 == Type::Text)
                            {
                                return Err(SqlError::new(
                                    "0A000",
                                    "unsupported partition column collation",
                                ));
                            }
                            if opts.required.is_some() {
                                local_required.insert(column.clone());
                                def.2 = opts.required;
                            }
                            if let Some(value) = opts.default {
                                if parents.iter().any(|parent| {
                                    let table = &catalog.tables[parent];
                                    table
                                        .columns
                                        .iter()
                                        .position(|c| c.name == column)
                                        .and_then(|i| table.defaults.get(&i))
                                        .is_some_and(|d| d.generation.is_some())
                                }) {
                                    return Err(SqlError::new(
                                        "0A000",
                                        "cannot override a generated partition column",
                                    ));
                                }
                                def.3 = Some(value);
                            }
                        }
                        inherited_checks = inheritance::definitions(
                            catalog,
                            &parents,
                            &local_columns,
                            &mut checks,
                            &mut copied_defaults,
                            notices,
                        )?;
                        table_like::inherit_storage(catalog, &parents, &mut copied_storage)?;
                        (name, definitions, checks, None, parents, tablespace)
                    }
                    Statement::CreateAs(name, aliases, select, options, parameters) => {
                        let data = options.data;
                        method = options.method;
                        storage = options.reloptions;
                        if name.schema.is_none() && catalog.relation_oids.contains_key(&name.name) {
                            if options.if_not_exists {
                                notices.push(SqlError::new(
                                    "42P07",
                                    format!("relation \"{}\" already exists, skipping", name.name),
                                ));
                                return Ok(if options.explain {
                                    explain::output(vec![])
                                } else {
                                    Output::command("CREATE TABLE AS")
                                });
                            }
                            return Err(SqlError::new(
                                "42P07",
                                format!("relation \"{}\" already exists", name.name),
                            ));
                        }
                        if options.explain {
                            if !matches!(select.sources.as_slice(), [Source::Series(..)])
                                || select.filter.is_some()
                                || !select.order.is_empty()
                                || select.limit.is_some()
                                || select.distinct
                                || !select.unions.is_empty()
                            {
                                return Err(SqlError::new(
                                    "0A000",
                                    "analyzed CTAS requires a simple series projection",
                                ));
                            }
                            explain_data = Some(data);
                        }
                        let (types, args): (Vec<_>, Vec<_>) = parameters.into_iter().unzip();
                        let plan = prepare_select_with_parameters_with_context(
                            *select,
                            source_catalog.unwrap_or(catalog),
                            &types,
                            context.into(),
                        )?;
                        if aliases.len() > plan.projections.len() {
                            return Err(SqlError::new(
                                "42601",
                                "too many column names were specified",
                            ));
                        }
                        let mut aliases = aliases.into_iter();
                        let definitions = plan
                            .describe()
                            .into_iter()
                            .map(|column| {
                                (aliases.next().unwrap_or(column.name), column.ty, None, None)
                            })
                            .collect();
                        (
                            name,
                            definitions,
                            Vec::new(),
                            Some((plan, data, args)),
                            Vec::new(),
                            None,
                        )
                    }
                    _ => unreachable!(),
                };
            require_writable(&name)?;
            if let Some(actor) = context.role_oid {
                for (_, ty, _, _) in &definitions {
                    source_catalog
                        .unwrap_or(catalog)
                        .check_range_usage(*ty, actor)?;
                }
            }
            let name = name.name;
            if definitions
                .iter()
                .any(|d| super::ranges::multirange::storage::unsupported(d.1))
            {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported multirange table column type",
                ));
            }
            if name.is_empty() || definitions.iter().any(|(n, _, _, _)| n.is_empty()) {
                return Err(SqlError::new(
                    "42602",
                    "empty identifiers are not supported",
                ));
            }
            if catalog.enum_types().vector.owns_name(&name)
                || (name == "hstore" && catalog.enum_types().hstore.is_some())
            {
                return Err(SqlError::new(
                    "42710",
                    format!("type \"{name}\" already exists"),
                ));
            }
            if catalog
                .enum_types()
                .resolve(Some("public"), &name)
                .is_some()
                || catalog.enum_types().multirange_named(&name).is_some()
            {
                return Err(SqlError::new(
                    "42710",
                    format!("type \"{name}\" already exists"),
                ));
            }
            if catalog.tables.contains_key(&name)
                || catalog.sequences.contains_key(&name)
                || catalog.views.contains_key(&name)
                || catalog.relation_oids.contains_key(&name)
            {
                return Err(SqlError::new(
                    "42P07",
                    format!("relation \"{name}\" already exists"),
                ));
            }
            if definitions.len() > MAX_HEAP_COLUMNS {
                return Err(SqlError::new(
                    "54011",
                    "tables can have at most 1600 columns",
                ));
            }
            if definitions.len() > MAX_COLUMNS && (!parents.is_empty() || !range_keys.is_empty())
                || catalog.tables.len() + catalog.sequences.len() + catalog.views.len()
                    >= MAX_RELATIONS
            {
                return Err(limit("catalog capacity exceeded"));
            }
            let mut names = BTreeSet::new();
            let mut columns = Vec::new();
            let mut not_null = BTreeSet::new();
            let mut not_null_names = BTreeMap::new();
            let mut given_names = BTreeSet::new();
            let mut used_names = catalog.constraint_names();
            used_names.extend(check_definitions.iter().filter_map(|def| def.name.clone()));
            let mut defaults = BTreeMap::new();
            let mut bytes = catalog.bounded_metadata_bytes()?
                + catalog.ownership_bytes()
                + catalog.relation_oid_bytes()
                + catalog
                    .sequences
                    .iter()
                    .map(|(name, definition)| definition.bytes(name))
                    .sum::<usize>()
                + catalog
                    .tables
                    .values()
                    .map(|table| {
                        table
                            .defaults
                            .values()
                            .map(defaults::StoredDefault::bytes)
                            .sum::<usize>()
                            + table.rows.bytes()
                    })
                    .sum::<usize>();
            bytes = bytes
                .checked_add(relation_identity::entry_bytes(&name) + inheritance::bytes(&parents))
                .filter(|bytes| *bytes <= MAX_CATALOG_BYTES)
                .ok_or_else(|| limit("volatile catalog memory limit exceeded"))?;
            for (column, ty, required, default) in definitions {
                catalog.enum_types().base.check_column(ty)?;
                if matches!(
                    ty,
                    Type::Record
                        | Type::Void
                        | Type::Cstring
                        | Type::AnyArray
                        | Type::AnyRange
                        | Type::Any
                        | Type::AnyCompatible
                        | Type::AnyCompatibleArray
                        | Type::AnyCompatibleRange
                        | Type::AnyMultiRange
                        | Type::AnyCompatibleMultiRange
                        | Type::AnyElement
                        | Type::AnyEnum
                ) {
                    return Err(SqlError::new(
                        "42P16",
                        format!("column \"{column}\" has pseudo-type {}", ty.name()),
                    ));
                }
                if !names.insert(column.clone()) {
                    return Err(SqlError::new(
                        "42701",
                        format!("column \"{column}\" specified more than once"),
                    ));
                }
                if let Some(explicit) = required {
                    let constraint = not_null::choose(
                        &name,
                        &column,
                        explicit,
                        &mut given_names,
                        &mut used_names,
                        &not_null_names,
                    )?;
                    bytes = bytes
                        .checked_add(not_null::name_bytes(&constraint))
                        .filter(|bytes| *bytes <= MAX_CATALOG_BYTES)
                        .ok_or_else(|| limit("volatile catalog memory limit exceeded"))?;
                    not_null.insert(columns.len());
                    not_null_names.insert(columns.len(), constraint);
                }
                let column = Column {
                    qualifier: Some(name.clone()),
                    name: column,
                    ty,
                };
                bytes = bytes
                    .checked_add(not_null::column_bytes(&column))
                    .filter(|n| *n <= MAX_CATALOG_BYTES)
                    .ok_or_else(|| limit("volatile catalog memory limit exceeded"))?;
                let mode = generation.remove(&column.name);
                let default = default
                    .or_else(|| sequences.remove(&column.name))
                    .or_else(|| {
                        mode.as_ref().map(|_| Expr {
                            position: 1,
                            kind: super::parser::ExprKind::Literal(Value::Null, column.ty),
                        })
                    });
                let value = if let Some(expr) = default {
                    Some(defaults::StoredDefault::new_with_catalog(
                        &expr,
                        &column,
                        catalog,
                        context.into(),
                    )?)
                } else {
                    copied_defaults.remove(&column.name)
                };
                if let Some(mut value) = value {
                    if mode.is_some() {
                        value.generation = mode;
                    }
                    bytes = bytes
                        .checked_add(value.bytes())
                        .filter(|n| *n <= MAX_CATALOG_BYTES)
                        .ok_or_else(|| limit("volatile catalog memory limit exceeded"))?;
                    defaults.insert(columns.len(), value);
                }
                columns.push(column);
            }
            let mut checks = BTreeMap::new();
            if !range_keys.is_empty() && !local_not_null.is_empty() {
                return Err(SqlError::new(
                    "0A000",
                    "not-null constraints on partitioned tables cannot be NO INHERIT",
                ));
            }
            let mut local_constraints = BTreeSet::new();
            for (index, label) in &not_null_names {
                if local_not_null.contains(&columns[*index].name) {
                    local_constraints.insert(label.clone());
                }
            }
            let mut inactive = BTreeSet::new();
            for super::parser::CheckDefinition {
                name: constraint,
                sql,
                unenforced,
                no_inherit,
            } in check_definitions
            {
                let constraint = checks::choose(&name, constraint, &sql, &used_names, catalog)?;
                if not_null_names.values().any(|name| name == &constraint) {
                    return Err(SqlError::new(
                        "23505",
                        "duplicate key value violates unique constraint \"pg_constraint_conrelid_contypid_conname_index\"",
                    ));
                }
                if checks.contains_key(&constraint) {
                    return Err(SqlError::new(
                        "42710",
                        format!("check constraint \"{constraint}\" already exists"),
                    ));
                }
                let constraint = not_null::choose(
                    &name,
                    "",
                    Some(constraint),
                    &mut given_names,
                    &mut used_names,
                    &not_null_names,
                )?;
                if no_inherit {
                    if !range_keys.is_empty() {
                        return Err(SqlError::new(
                            "42P16",
                            format!(
                                "cannot add NO INHERIT constraint to partitioned table \"{name}\""
                            ),
                        ));
                    }
                    local_constraints.insert(constraint.clone());
                }
                if unenforced {
                    inactive.insert(constraint.clone());
                }
                checks.insert(constraint, sql);
            }
            let plan = generated::Plan::compile(&columns, &defaults)?;
            if plan.has_virtual()
                && (!checks.is_empty()
                    || !parents.is_empty()
                    || not_null.iter().any(|i| {
                        matches!(
                            defaults.get(i).and_then(|d| d.generation.as_ref()),
                            Some(Generation::Virtual(_))
                        )
                    }))
            {
                return Err(SqlError::new(
                    "0A000",
                    "constraints or inheritance with virtual columns are unsupported",
                ));
            }
            checks::compile(&checks, &columns, catalog)?;
            if bytes
                .checked_add(checks::bytes(&checks))
                .is_none_or(|bytes| bytes > MAX_CATALOG_BYTES)
            {
                return Err(limit("volatile catalog memory limit exceeded"));
            }
            // Build the complete row set before reserving an OID or publishing a table.
            let (rows, tag) = if let Some((plan, data, args)) = source {
                let initial_bytes = bytes;
                let mut values = Vec::new();
                if data {
                    let context = context.with_relations(&plan.relations);
                    plan.validate_execution(&args, context)?;
                    let mut store_row = |row: &[Value]| {
                        if values.len() == MAX_TABLE_ROWS {
                            return Err(limit("CREATE TABLE AS row limit exceeded"));
                        }
                        // Catch unsupported projected representations before the WAL commit.
                        for (value, column) in row.iter().zip(&columns) {
                            if !stored_value_valid(value, column.ty) {
                                return Err(SqlError::new(
                                    "0A000",
                                    format!("cannot store projected column {}", column.name),
                                ));
                            }
                            bytes = bytes
                                .checked_add(value.bytes())
                                .filter(|n| {
                                    *n <= MAX_CATALOG_BYTES && *n - initial_bytes <= MAX_BYTES
                                })
                                .ok_or_else(|| limit("volatile catalog memory limit exceeded"))?;
                        }
                        values.push(row.to_vec());
                        Ok(true)
                    };
                    if plan.union.is_none()
                        && let Some(table) = union::identity_table(&plan)
                    {
                        for row in table.rows.iter() {
                            context.check_timeout()?;
                            store_row(row)?;
                        }
                    } else {
                        plan.visit_rows(&args, context, &mut store_row)?;
                    }
                }
                let tag = if data {
                    format!("SELECT {}", values.len())
                } else {
                    "CREATE TABLE AS".into()
                };
                (rows::Rows::from(values), tag)
            } else {
                (rows::Rows::default(), "CREATE TABLE".into())
            };
            if !defaults.is_empty() {
                let mut ids = catalog.default_ids()?;
                for default in defaults.values_mut().filter(|d| d.has_definition()) {
                    default.oid = Some(
                        ids.next()
                            .ok_or_else(|| limit("default OID space exhausted"))?,
                    );
                }
            }
            crate::sql::parser::Expr::check_key_calls(
                &key_calls,
                &mut range_offsets,
                &columns,
                &catalog.routines,
            )?;
            if !hash_ops.is_empty() && !key_calls.is_empty() {
                return Err(SqlError::new(
                    "0A000",
                    "SQL hash key expressions are unsupported",
                ));
            }
            if !range_keys.is_empty() {
                if range_keys.len() > 32 {
                    return Err(limit("too many partition keys"));
                }
                let mut unique = BTreeSet::new();
                for (index, key) in range_keys.iter().enumerate() {
                    let position = key_positions[index];
                    if inheritance::system_column(key) {
                        return Err(SqlError::new(
                            "42P17",
                            format!(r#"cannot use system column "{key}" in partition key"#),
                        )
                        .at(position));
                    }
                    if !unique.insert(key) {
                        return Err(SqlError::new("42701", "duplicate partition key"));
                    }
                    let Some(column) = columns.iter().find(|c| &c.name == key) else {
                        return Err(SqlError::new(
                            "42703",
                            format!("column \"{key}\" named in partition key does not exist"),
                        )
                        .at(position));
                    };
                    if hash_ops.is_empty() {
                        if let Some(order) = partition_order::resolve(
                            catalog,
                            key_classes.get(&index),
                            key_collations.get(&index).map(String::as_str),
                            column.ty,
                        )? {
                            if list_key {
                                return Err(SqlError::new(
                                    "0A000",
                                    "custom LIST ordering is unsupported",
                                ));
                            }
                            catalog
                                .partitions
                                .orders
                                .entry(name.clone())
                                .or_default()
                                .insert(index, order);
                        }
                    }
                }
                if !hash_ops.is_empty() {
                    catalog.add_hash_keys(&name, &columns, &range_keys, hash_ops)?;
                }
                if list_key {
                    if let Some(whole) = row_key {
                        catalog.partitions.row_keys.insert(name.clone(), whole);
                    } else if range_keys.len() == 1
                        && list_divisor.is_none()
                        && columns.iter().any(|c| {
                            c.name == range_keys[0]
                                && (c.ty == Type::Text
                                    || !list_lower
                                        && matches!(
                                            c.ty,
                                            Type::Varchar(_)
                                                | Type::Character(_)
                                                | Type::Bool
                                                | Type::Scalar(crate::sql::discovery::Kind::Money)
                                        ))
                        })
                    {
                        catalog
                            .partitions
                            .text_keys
                            .insert(name.clone(), list_lower);
                    } else if list_lower
                        || range_keys.len() != 1
                        || !columns.iter().any(|c| {
                            c.name == range_keys[0]
                                && matches!(c.ty, Type::Int2 | Type::Int4 | Type::Int8)
                        })
                    {
                        return Err(SqlError::new(
                            "0A000",
                            "list partitions require one supported integer or text key",
                        ));
                    }
                    if let Some(n) = list_divisor {
                        catalog.partitions.divisors.insert(name.clone(), n);
                    }
                    catalog.partitions.lists.insert(name.clone());
                }
                if !range_offsets.is_empty() {
                    catalog
                        .partitions
                        .range_offsets
                        .insert(name.clone(), range_offsets);
                }
                catalog.range_keys.insert(name.clone(), range_keys);
            }
            if default_bound {
                catalog.add_default_child(&name, &parents)?;
            }
            if let Some(bound) = &text_bound {
                catalog.add_text_child(&name, &parents, bound)?;
            }
            let tuple_child = tuple_bound.is_some();
            if let Some(bound) = tuple_bound {
                catalog.add_tuple_child_at(&name, &parents, bound, &bound_positions)?;
            }
            if let Some(bound) = range_bound {
                catalog
                    .add_range_child(&name, &parents, bound, list_bound)
                    .map_err(|err| match (err.code, bound_value_position) {
                        ("42P17", Some(pos)) if list_bound => err.at(pos),
                        _ => err,
                    })?;
            }
            if let Some(bound) = hash_bound {
                catalog.add_hash_child(&name, &parents, bound).map_err(
                    |err| match bound_position {
                        Some(pos) if err.code == "42P17" && err.detail.is_none() => err.at(pos),
                        _ => err,
                    },
                )?;
            }
            // Reading the source can repopulate the metadata caches.
            catalog.class_catalog.take();
            catalog.column_catalogs = Default::default();
            let (oid, mut options) = catalog.reserve_heap(&name, &columns, &defaults, bytes)?;
            let explicit_method = method
                .as_deref()
                .map(|m| catalog.table_method(m))
                .transpose()?;
            let parent_method = catalog
                .partitions
                .children
                .get(&name)
                .and_then(|(parent, ..)| catalog.tables.get(parent)?.options.as_ref()?.method);
            let resolved = match explicit_method.or(parent_method) {
                None if !catalog.partitioned(&name)
                    && context.default_method.is_some_and(|m| m != "heap") =>
                {
                    Some(catalog.table_method(context.default_method.unwrap())?)
                }
                other => other,
            };
            if let Some(id) = resolved {
                options.get_or_insert_with(Default::default).method = Some(id);
            }
            for (column, strategy) in copied_storage {
                use super::parser::StorageStrategy;
                let slot = columns
                    .iter()
                    .position(|c| c.name == column)
                    .ok_or_else(|| limit("missing copied storage column"))?;
                let opts = options.get_or_insert_with(Default::default);
                match strategy {
                    StorageStrategy::External => opts.external.push(slot),
                    StorageStrategy::Plain => opts.plain.push(slot),
                    StorageStrategy::Main => opts.main_slots.push(slot),
                    StorageStrategy::Extended => (),
                    StorageStrategy::Compression(..) => {
                        return Err(limit("invalid copied storage strategy"));
                    }
                }
            }
            for (column, modifier) in base_modifiers {
                let slot = columns
                    .iter()
                    .position(|c| c.name == column)
                    .ok_or_else(|| limit("unknown base modifier column"))?;
                options
                    .get_or_insert_with(Default::default)
                    .base_modifiers
                    .insert(slot, modifier);
            }
            for (column, method) in compression {
                let slot = columns
                    .iter()
                    .position(|c| c.name == column)
                    .ok_or_else(|| limit("unknown compression column"))?;
                if toast::pglz(columns[slot].ty, &method)? {
                    options.get_or_insert_with(Default::default).pglz.push(slot);
                }
            }
            catalog.relation_oids.insert(name.clone(), oid);
            catalog.tables.insert(
                name.clone(),
                Table {
                    tablespace,
                    heap: None,
                    unlogged,
                    autovacuum_disabled: false,
                    options,
                    estimated_rows: None,
                    null_counts: None,
                    attribute_stats: Vec::new(),
                    primary_key: None,
                    parents,
                    inherited_slots: Vec::new(),
                    dropped_slots: Vec::new(),
                    declared_local: columns
                        .iter()
                        .enumerate()
                        .filter_map(|(i, c)| local_columns.contains(&c.name).then_some(i as u8))
                        .collect(),
                    foreign_keys: Vec::new(),
                    triggers: Vec::new(),
                    rules: Vec::new(),
                    unique_indexes: Vec::new(),
                    ordered_indexes: Vec::new(),
                    gist_indexes: Vec::new(),
                    brin_indexes: Vec::new(),
                    gin_indexes: Vec::new(),
                    checks,
                    columns,
                    rows,
                    not_null,
                    constraint_oids: Default::default(),
                    replica: None,
                    not_null_format: Some(1),
                    not_null_names: Some(not_null_names),
                    defaults,
                },
            );
            if row_key.is_some() {
                catalog.register_row_type(name.clone(), catalog.relation_oids[&name])?;
            }
            if !storage.is_empty() {
                reloptions::apply(catalog, &name, storage, false)?;
            }
            catalog.refresh_constraints(&name)?;
            let created = catalog.tables.get_mut(&name).expect("created table");
            for label in local_constraints {
                created
                    .constraint_oids
                    .get_mut(&label)
                    .expect("assigned constraint")
                    .no_inherit = true;
            }
            for label in inactive {
                created
                    .constraint_oids
                    .get_mut(&label)
                    .expect("CHECK identity")
                    .unenforced = true;
            }
            if !created.parents.is_empty() {
                for label in inherited_checks {
                    created
                        .constraint_oids
                        .get_mut(&label)
                        .expect("inherited CHECK identity")
                        .local = false;
                }
                for (&i, n) in created.not_null_names.iter().flatten() {
                    created
                        .constraint_oids
                        .get_mut(n)
                        .expect("assigned constraint")
                        .local = local_required.contains(&created.columns[i].name);
                }
            }
            if tuple_child
                || range_bound.is_some()
                || default_bound
                || text_bound.is_some()
                || hash_bound.is_some()
            {
                catalog.inherit_partition_key(&name, context)?;
                return Ok(Output::command(tag));
            }
            if let Some(executed) = explain_data {
                let mut lines = Vec::new();
                let stats = |rows: usize| {
                    if executed {
                        format!("(actual rows={rows}.00 loops=1)")
                    } else {
                        "(never executed)".to_owned()
                    }
                };
                explain::node(
                    &mut lines,
                    0,
                    &format!("ProjectSet {}", stats(created.rows.len())),
                );
                explain::node(&mut lines, 1, &format!("Result {}", stats(1)));
                return Ok(explain::output(lines));
            }
            Ok(Output::command(tag))
        }
        Statement::Truncate(names, options) => {
            truncate::execute(catalog, &names, context, &options, notices)?;
            Ok(Output::command("TRUNCATE TABLE"))
        }
        Statement::Drop(mut names, cascade, if_exists) => {
            if if_exists {
                let mut resolved = Vec::new();
                for name in names {
                    require_writable_with_path(&name, context.search_path, "table")?;
                    if !catalog.relation_oids.contains_key(&name.name)
                        && !catalog.is_foreign_table(&name.name)
                        && !catalog.tables.contains_key(&name.name)
                    {
                        notices.push(SqlError::new(
                            "00000",
                            format!("table \"{name}\" does not exist, skipping"),
                        ));
                    } else {
                        resolved.push(name)
                    }
                }
                if resolved.is_empty() {
                    return Ok(Output::command("DROP TABLE"));
                }
                names = resolved;
            }
            if cascade {
                drop_tables::expand_inheritance(catalog, &mut names, notices);
            }
            for name in &names {
                catalog.require_ordinary(&name.name)?;
                if let Some(id) = catalog.relation_oids.get(&name.name)
                    && catalog.routines.definitions.values().any(|d| {
                        d.sql
                            .as_ref()
                            .and_then(|s| s.atomic_targets.as_ref())
                            .is_some_and(|targets| targets.contains(id))
                    })
                {
                    return Err(SqlError::new(
                        "2BP01",
                        format!("cannot drop table {name} because other objects depend on it"),
                    ));
                }
            }
            if cascade && catalog.temporary.is_some() {
                drop_tables::temporary_cascade(catalog, &names, context.search_path, notices)?;
            } else {
                drop_tables::execute(catalog, &names, context.search_path)?;
            }
            Ok(Output::command("DROP TABLE"))
        }
        Statement::CreateSequence(name, options) => {
            let definition = super::sequence::Definition::new(options)?;
            require_writable(&name)?;
            if catalog.enum_types().vector.owns_name(&name.name) {
                return Err(SqlError::new(
                    "42710",
                    format!("type \"{}\" already exists", name.name),
                ));
            }
            if catalog
                .enum_types()
                .resolve(Some("public"), &name.name)
                .is_some()
                || catalog.enum_types().multirange_named(&name.name).is_some()
            {
                return Err(SqlError::new(
                    "42710",
                    format!("type \"{}\" already exists", name.name),
                ));
            }
            if name.name.is_empty() {
                return Err(SqlError::new(
                    "42602",
                    "empty identifiers are not supported",
                ));
            }
            if catalog.tables.contains_key(&name.name)
                || catalog.sequences.contains_key(&name.name)
                || catalog.views.contains_key(&name.name)
                || catalog.relation_oids.contains_key(&name.name)
            {
                return Err(SqlError::new(
                    "42P07",
                    format!("relation \"{}\" already exists", name.name),
                ));
            }
            if catalog.tables.len() + catalog.sequences.len() + catalog.views.len() >= MAX_RELATIONS
            {
                return Err(limit("catalog capacity exceeded"));
            }
            let bytes = catalog.bounded_metadata_bytes()?
                + catalog.ownership_bytes()
                + catalog.relation_oid_bytes()
                + catalog
                    .sequences
                    .iter()
                    .map(|(name, definition)| definition.bytes(name))
                    .sum::<usize>()
                + catalog
                    .tables
                    .values()
                    .map(|table| {
                        table
                            .defaults
                            .values()
                            .map(defaults::StoredDefault::bytes)
                            .sum::<usize>()
                            + table.rows.bytes()
                    })
                    .sum::<usize>();
            if bytes
                .checked_add(
                    definition.bytes(&name.name) + relation_identity::entry_bytes(&name.name),
                )
                .is_none_or(|total| total > MAX_CATALOG_BYTES)
            {
                return Err(limit("volatile catalog memory limit exceeded"));
            }
            catalog.insert_sequence(name.name, definition)?;
            Ok(Output::command("CREATE SEQUENCE"))
        }
        Statement::DropSequence(name) => {
            require_writable_with_path(&name, context.search_path, "sequence")?;
            catalog.drop_sequence(&name)?;
            Ok(Output::command("DROP SEQUENCE"))
        }
        statement @ Statement::Mutation(..) => {
            Mutation::prepare(statement, catalog, None, context.into())?.execute(
                catalog,
                &[],
                context,
            )
        }
        Statement::InsertCte(..) => Err(SqlError::new(
            "0A000",
            "INSERT WITH requires session execution",
        )),
        Statement::InsertSelect(name, columns, select, returning, conflict) => {
            prepare_insert_select(name, columns, *select, catalog, context, conflict, &[])?
                .with_returning(&returning)?
                .execute_with_context(catalog, &[], context)
        }
        Statement::Insert(name, columns, inputs, returning, conflict, queries) => {
            prepare_insert_values(
                name,
                columns,
                inputs,
                queries,
                catalog,
                None,
                context.into(),
            )?
            .with_returning(&returning)?
            .with_conflict(conflict)
            .execute_with_context(catalog, &[], context)
        }
        Statement::ExplainInsert(inner, json) => {
            let Statement::Insert(name, columns, inputs, returning, conflict, queries) = *inner
            else {
                return Err(SqlError::new("0A000", "unsupported EXPLAIN INSERT source"));
            };
            prepare_insert_values(
                name,
                columns,
                inputs,
                queries,
                catalog,
                None,
                context.into(),
            )?
            .with_returning(&returning)?
            .with_conflict(conflict)
            .explain_conflict(catalog, context, json)
        }
        Statement::Explain(select, verbose, mode) => {
            use crate::sql::parser::ExplainMode;
            let query =
                prepare_select_with_parameters_with_context(select, catalog, &[], context.into())?;
            if mode == ExplainMode::LockRows {
                return table_plan::Plan::locking(&query, context.scans)
                    .ok_or_else(explain::unsupported)?
                    .explain(&query, context);
            }
            if mode == ExplainMode::AnalyzeJson {
                return table_plan::Plan::build(&query, context.scans)
                    .ok_or_else(explain::unsupported)?
                    .analyze_json(&query, context);
            }
            if mode == ExplainMode::Analyze {
                return table_plan::Plan::build(&query, context.scans)
                    .ok_or_else(explain::unsupported)?
                    .analyze_text(&query, context);
            }
            let costs = mode == ExplainMode::Costs;
            if !verbose && let Some(scan) = brin::HeapAggregate::build(&query, context.scans) {
                return scan.explain(&query, context, costs);
            }
            if costs {
                return Err(SqlError::new(
                    "0A000",
                    "only EXPLAIN (COSTS OFF) SELECT is supported",
                ));
            }
            explain::plan(&query, context, verbose)
        }
        Statement::LockRows(select) => {
            prepare_select_with_parameters_with_context(*select, catalog, &[], context.into())?
                .execute_with_context(&[], context)
        }
        Statement::Select(select) => {
            prepare_select_with_parameters_with_context(select, catalog, &[], context.into())?
                .execute_with_context(&[], context)
        }
        Statement::UnresolvedDrop(error) => Err(*error),
        Statement::ConditionalDrop(..) => Err(SqlError::new(
            "0A000",
            "conditional drops require a session",
        )),
        Statement::Prepared(_) => Err(SqlError::new(
            "0A000",
            "SQL prepared statements require a session",
        )),
        Statement::CopyFrom(..) => Err(SqlError::new(
            "0A000",
            "COPY requires the simple-query COPY protocol",
        )),
    }
}

fn page_end<T>(
    rows: &[T],
    start: usize,
    length: usize,
    ties: bool,
    peers: impl Fn(&T, &T) -> bool,
) -> usize {
    let mut end = start + length;
    if ties && length != 0 {
        let last = &rows[end - 1];
        while end < rows.len() && peers(last, &rows[end]) {
            end += 1;
        }
    }
    end
}

fn page_count(
    bound: Option<&Bound>,
    clause: &str,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Option<u64>> {
    match bound
        .map(|bound| bind::evaluate(bound, &[], parameters, context))
        .transpose()?
    {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Integer(n)) if n >= 0 => Ok(Some(n as u64)),
        Some(Value::Integer(_)) => Err(SqlError::new(
            if clause == "OFFSET" { "2201X" } else { "2201W" },
            format!("{clause} must not be negative"),
        )),
        _ => unreachable!("pagination count bound as int8"),
    }
}

struct SourcePlan<'a> {
    columns: Vec<Column>,
    kind: SourceKind<'a>,
}

enum SourceKind<'a> {
    Table(&'a Table, String),
    Heap(&'a Table, String, Option<Box<tid_plan::Count>>),
    Sample(Box<sample::Plan<'a>>),
    FullUsing(Box<SourcePlan<'a>>, Box<SourcePlan<'a>>, usize, usize),
    Inherited(Vec<inheritance::Part<'a>>),
    View(Box<PreparedSelect<'a>>),
    Derived(Box<PreparedSelect<'a>>, bool),
    Recursive(Box<recursive::Plan<'a>>),
    Working,
    NumaAllocations,
    PartitionLookup(Box<Bound>, &'a Table, &'a Table, bool),
    TableFunction(table_function::Plan),
    Series(Vec<Bound>),
    LateralSeries(Vec<Bound>),
    LateralValues(Vec<Vec<Bound>>),
    Join(
        Box<SourcePlan<'a>>,
        Box<SourcePlan<'a>>,
        Bound,
        super::parser::JoinType,
    ),
}

// Scans can carry system columns alongside the stored attributes.
// Keep them addressable by name without expanding them through either star.
fn catalog_system_columns(plan: &SourcePlan<'_>, offset: usize, hidden: &mut BTreeSet<usize>) {
    match &plan.kind {
        SourceKind::Table(table, name) if super::regclass::catalog_oid(name).is_some() => {
            for (index, column) in table.columns.iter().enumerate() {
                if matches!(column.name.as_str(), "ctid" | "tableoid") {
                    hidden.insert(offset + index);
                }
            }
        }
        SourceKind::FullUsing(a, b, ..) => {
            for (base, input) in [(offset, a), (offset + a.columns.len(), b)] {
                if matches!(input.kind, SourceKind::Inherited(_)) {
                    hidden.insert(base + input.columns.len() - 1);
                }
            }
        }
        SourceKind::Join(a, b, ..) => {
            catalog_system_columns(a, offset, hidden);
            catalog_system_columns(b, offset + a.columns.len(), hidden);
        }
        _ => {}
    }
}

fn add_qualifier(qualifiers: &mut BTreeSet<String>, qualifier: &str) -> Result<()> {
    if !qualifiers.insert(qualifier.to_owned()) {
        return Err(SqlError::new(
            "42712",
            format!("table name \"{qualifier}\" specified more than once"),
        ));
    }
    Ok(())
}

fn bind_source<'a>(
    source: Source,
    catalog: &'a Catalog,
    qualifiers: &mut BTreeSet<String>,
    aliases: &mut BTreeMap<String, String>,
    originals: &mut BTreeSet<String>,
    depth: usize,
    context: BindingContext,
) -> Result<SourcePlan<'a>> {
    let (plan, visible) = bind_source_columns(
        source, catalog, qualifiers, aliases, originals, depth, context,
    )?;
    if visible.len() != plan.columns.len() {
        return Err(SqlError::new(
            "0A000",
            "JOIN USING requires a SELECT source",
        ));
    }
    Ok(plan)
}

fn label_derived(
    columns: &mut [Column],
    alias: &Option<String>,
    labels: Vec<String>,
) -> Result<()> {
    if labels.len() > columns.len() {
        return Err(SqlError::new(
            "42P10",
            format!(
                "table \"{}\" has {} columns available but {} columns specified",
                alias.as_deref().unwrap_or_default(),
                columns.len(),
                labels.len()
            ),
        ));
    }
    for (column, label) in columns.iter_mut().zip(labels) {
        column.name = label;
    }
    for column in columns {
        column.qualifier.clone_from(alias);
    }
    Ok(())
}

fn bind_derived<'a>(
    query: Select,
    alias: Option<String>,
    mode: super::parser::DerivedMode,
    labels: Vec<String>,
    catalog: &'a Catalog,
    qualifiers: &mut BTreeSet<String>,
    context: BindingContext,
) -> Result<SourcePlan<'a>> {
    if matches!(
        mode,
        super::parser::DerivedMode::Lateral | super::parser::DerivedMode::LateralValues
    ) {
        return Err(SqlError::new("0A000", "unsupported LATERAL source"));
    }
    let scalar = mode == super::parser::DerivedMode::Scalar;
    if let Some(name) = &alias {
        add_qualifier(qualifiers, name)?;
    }
    // Bind against the catalog alone, without any columns from siblings.
    let mut plan = prepare_select_bound(query, catalog, &[], None, context)?;
    let mut columns = plan.describe();
    label_derived(&mut columns, &alias, labels)?;
    plan.relations = Default::default();
    Ok(SourcePlan {
        columns,
        kind: SourceKind::Derived(Box::new(plan), scalar),
    })
}

fn expand_set_source(source: Source, catalog: &Catalog, context: BindingContext) -> Result<Source> {
    if let Source::Function(name, args) = &source {
        if args.is_empty() && context.search_path.public_visible(None) {
            for (_, d) in catalog.routines.named("public", name) {
                if d.sql.as_ref().is_some_and(|s| {
                    s.args.is_empty() && (!s.outputs.is_empty() || s.output_name.is_some())
                }) {
                    return Ok(Source::TableFunction(
                        crate::sql::parser::TableFunction::Routine(name.clone()),
                        Vec::new(),
                        name.clone(),
                        Vec::new(),
                    ));
                }
                if let Some(sql) = d.sql.as_ref().filter(|s| s.setof && s.outputs.is_empty()) {
                    let table = sql.set_source(&d.body, catalog)?;
                    return Ok(Source::Table(table, Some(name.clone())));
                }
            }
        }
    }
    Ok(source)
}

fn bind_source_columns<'a>(
    source: Source,
    catalog: &'a Catalog,
    qualifiers: &mut BTreeSet<String>,
    aliases: &mut BTreeMap<String, String>,
    originals: &mut BTreeSet<String>,
    depth: usize,
    context: BindingContext,
) -> Result<(SourcePlan<'a>, Vec<usize>)> {
    if depth > 64 {
        return Err(limit("join nesting limit exceeded"));
    }
    if let Source::Function(name, args) = &source {
        if args.is_empty() && context.search_path.public_visible(None) {
            for (_, d) in catalog.routines.named("public", name) {
                let Some(sig) = d
                    .sql
                    .as_ref()
                    .filter(|s| s.plpgsql && s.setof && s.args.is_empty() && !s.outputs.is_empty())
                else {
                    continue;
                };
                let query = super::parser::function::return_query(&d.body, catalog.enum_types())?;
                let labels = sig.outputs.iter().map(|o| o.name.clone()).collect();
                let plan = bind_derived(
                    query,
                    Some(name.clone()),
                    super::parser::DerivedMode::Table,
                    labels,
                    catalog,
                    qualifiers,
                    context,
                )?;
                if plan
                    .columns
                    .iter()
                    .map(|c| c.ty)
                    .ne(sig.outputs.iter().map(|o| o.ty))
                {
                    return Err(SqlError::new(
                        "42804",
                        "structure of query does not match function result type",
                    ));
                }
                let visible = (0..plan.columns.len()).collect();
                return Ok((plan, visible));
            }
        }
    }
    let source = expand_set_source(source, catalog, context)?;
    let only = matches!(&source, Source::Only(..));
    let plan = match source {
        Source::Recursive(query, labels, qualifier) => {
            add_qualifier(qualifiers, &qualifier)?;
            recursive::prepare(*query, labels, qualifier, catalog, context)
        }
        Source::Working(qualifier) => {
            add_qualifier(qualifiers, &qualifier)?;
            let mut columns = context.working_columns.to_vec();
            for col in &mut columns {
                col.qualifier = Some(qualifier.clone());
            }
            Ok(SourcePlan {
                columns,
                kind: SourceKind::Working,
            })
        }
        Source::Derived(query, alias, mode, labels) => {
            bind_derived(*query, alias, mode, labels, catalog, qualifiers, context)
        }
        Source::Sample(name, alias, method, args) => {
            let mut plan = bind_source(
                Source::Table(name.clone(), alias),
                catalog,
                qualifiers,
                aliases,
                originals,
                depth + 1,
                context,
            )?;
            plan.kind = sample::bind(plan.kind, &name, method, args, &[], context, catalog)?;
            Ok(plan)
        }
        Source::Table(name, alias) | Source::Only(name, alias) => {
            let (columns, kind) =
                if name.catalog_visible() && name.name == super::regclass::NUMA_VIEW {
                    (
                        system_catalogs::numa_columns(&name.name),
                        SourceKind::NumaAllocations,
                    )
                } else if let Some(definition) = catalog
                    .views
                    .get(&name.name)
                    .filter(|_| context.search_path.public_visible(name.schema.as_deref()))
                {
                    let query = view_query::StoredQuery::decode(definition.as_bytes())?;
                    if context.view_descriptors {
                        // Definition binding needs the exposed columns, never rows.
                        (query.columns().to_vec(), SourceKind::Working)
                    } else {
                        let plan = query.prepare(catalog, context)?;
                        (plan.describe(), SourceKind::View(Box::new(plan)))
                    }
                } else {
                    let table = table_with_path(catalog, &name, context.search_path)?;
                    (
                        table.columns.clone(),
                        inheritance::source(catalog, &name.name, table, only)?,
                    )
                };
            let name = name.name;
            if !originals.insert(name.clone()) {
                aliases.remove(&name);
            } else if let Some(alias) = &alias {
                aliases.insert(name.clone(), alias.clone());
            }
            let qualifier = alias.unwrap_or(name);
            add_qualifier(qualifiers, &qualifier)?;
            Ok(SourcePlan {
                columns: columns
                    .iter()
                    .map(|column| Column {
                        qualifier: Some(qualifier.clone()),
                        ..column.clone()
                    })
                    .collect(),
                kind,
            })
        }
        Source::Series(alias, args) => {
            add_qualifier(qualifiers, &alias)?;
            series::plan(alias, args, &[], context)
        }
        Source::Subscripts(..) => Err(SqlError::new(
            "0A000",
            "generate_subscripts requires an ARRAY projection",
        )),
        Source::PartitionOrdinal(name, args, alias, labels) => {
            add_qualifier(qualifiers, &alias)?;
            let mut plan = partition_lookup::plan(name, args, catalog, context)?;
            plan.columns.push(Column {
                qualifier: None,
                name: "ordinality".into(),
                ty: Type::Int8,
            });
            if labels.len() > plan.columns.len() {
                return Err(SqlError::new(
                    "42P10",
                    "too many partition function column aliases",
                ));
            }
            for col in &mut plan.columns {
                col.qualifier = Some(alias.clone())
            }
            for (col, label) in plan.columns.iter_mut().zip(labels) {
                col.name = label
            }
            Ok(plan)
        }
        Source::Function(name, args)
            if matches!(
                name.as_str(),
                "pg_partition_ancestors" | "pg_partition_tree"
            ) =>
        {
            add_qualifier(qualifiers, &name)?;
            partition_lookup::plan(name, args, catalog, context)
        }
        Source::TableFunction(function, args, alias, labels) => {
            add_qualifier(qualifiers, &alias)?;
            table_function::plan(function, args, alias, labels, &[], context, catalog)
        }
        Source::Function(name, _) => Err(SqlError::new(
            "42883",
            format!("unsupported table function: {name}"),
        )),
        Source::Join(..) | Source::Using(..) => {
            return bind_join_columns(
                source, catalog, qualifiers, aliases, originals, depth, context,
            );
        }
    }?;
    let visible = (0..plan.columns.len()).collect();
    Ok((plan, visible))
}

fn bind_join_columns<'a>(
    source: Source,
    catalog: &'a Catalog,
    qualifiers: &mut BTreeSet<String>,
    aliases: &mut BTreeMap<String, String>,
    originals: &mut BTreeSet<String>,
    depth: usize,
    context: BindingContext,
) -> Result<(SourcePlan<'a>, Vec<usize>)> {
    let (left, right, mut on, keys, join_type) = match source {
        Source::Join(a, b, on, kind) => (a, b, Some(on), None, kind),
        Source::Using(a, b, keys, kind) => (a, b, None, keys, kind),
        _ => unreachable!(),
    };
    let inaccessible = qualifiers.clone();
    let (mut left, mut visible) = bind_source_columns(
        *left,
        catalog,
        qualifiers,
        aliases,
        originals,
        depth + 1,
        context,
    )?;
    let (mut right, mut right_visible) = if matches!(join_type, super::parser::JoinType::Cross)
        && let Source::TableFunction(function, args, alias, labels) = *right
    {
        add_qualifier(qualifiers, &alias)?;
        let plan = table_function::plan(
            function,
            args,
            alias,
            labels,
            &left.columns,
            context,
            catalog,
        )?;
        let visible = (0..plan.columns.len()).collect();
        (plan, visible)
    } else {
        bind_source_columns(
            *right,
            catalog,
            qualifiers,
            aliases,
            originals,
            depth + 1,
            context,
        )?
    };
    if depth == 0
        && catalog.temporary.is_none()
        && on
            .as_mut()
            .map(heap::requested)
            .transpose()?
            .unwrap_or(false)
    {
        for (plan, slots) in [(&mut left, &mut visible), (&mut right, &mut right_visible)] {
            if let SourceKind::Table(table, name) = &plan.kind {
                if (catalog.tables.contains_key(name)
                    || (catalog.temporary.is_none()
                        && super::catalog_fk_data::TABLES
                            .iter()
                            .any(|(relation, _)| name == relation)))
                    && !table.columns.iter().any(|c| c.name == "ctid")
                {
                    slots.push(plan.columns.len());
                    plan.columns.push(heap::system_column(
                        plan.columns.first().and_then(|c| c.qualifier.clone()),
                    ));
                    plan.kind = SourceKind::Heap(table, name.clone(), None);
                }
            }
        }
    }
    let full_using = on.is_none() && matches!(join_type, super::parser::JoinType::Full);
    if full_using {
        // Keep synthetic system columns out of the visible USING/NATURAL key sets.
        inheritance::with_tableoid(&mut left, catalog)?;
        inheritance::with_tableoid(&mut right, catalog)?;
    }
    if left.columns.len() + right.columns.len() > MAX_SOURCE_COLUMNS {
        return Err(limit("join column limit exceeded"));
    }
    let mut columns = left.columns.clone();
    columns.extend(right.columns.clone());
    let split = visible.len();
    visible.extend(right_visible.into_iter().map(|i| i + left.columns.len()));
    let on = if let Some(expr) = on {
        bind::join_condition(
            &expr,
            &columns,
            &inaccessible,
            aliases,
            BindingContext {
                scalar_sources: &table_function::scalar_sources([&left, &right]),
                visible_columns: Some(&visible),
                ..context
            },
        )?
    } else {
        join_using::bind(keys.as_deref(), &columns, &mut visible, split, context)?
    };
    if full_using {
        let Some((l, r)) = equality_pair(&on, left.columns.len()) else {
            return Err(SqlError::new(
                "0A000",
                "FULL JOIN USING requires a single integer key",
            ));
        };
        if columns.len() == MAX_SOURCE_COLUMNS {
            return Err(limit("join column limit exceeded"));
        }
        // The unqualified key is coalesced. Both original keys remain addressable.
        visible[0] = columns.len();
        columns.push(Column {
            qualifier: None,
            ..columns[l].clone()
        });
        return Ok((
            SourcePlan {
                columns,
                kind: SourceKind::FullUsing(Box::new(left), Box::new(right), l, r),
            },
            visible,
        ));
    }
    if matches!(join_type, super::parser::JoinType::Full)
        && (!matches!(left.kind, SourceKind::Table(..))
            || !matches!(right.kind, SourceKind::Table(..))
            || predicate::full_key(&on, left.columns.len()).is_none())
    {
        return Err(SqlError::new(
            "0A000",
            "FULL JOIN requires a direct integer equality between two tables",
        ));
    }
    Ok((
        SourcePlan {
            columns,
            kind: SourceKind::Join(Box::new(left), Box::new(right), on, join_type),
        },
        visible,
    ))
}

fn integer_column(expr: &Bound) -> Option<usize> {
    let column = match &expr.kind {
        Kind::Cast(inner, _)
            if matches!(
                (inner.ty, expr.ty),
                (Type::Int2, Type::Int4 | Type::Int8)
                    | (Type::Int4, Type::Int8)
                    | (
                        Type::Regproc | Type::Regclass | Type::Regnamespace | Type::Regtype,
                        Type::Oid
                    )
            ) =>
        {
            inner.as_ref()
        }
        _ => expr,
    };
    match column.kind {
        Kind::Column(index) => Some(index),
        _ => None,
    }
}

// For large plain equality joins, probe only matching keys. Preserve input
// order inside each bucket, including duplicate keys, and never match NULL.
fn equality_pair(on: &Bound, width: usize) -> Option<(usize, usize)> {
    let Kind::Binary(op, a, b) = &on.kind else {
        return None;
    };
    if op != "="
        || a.ty != b.ty
        || !matches!(a.ty, Type::Int2 | Type::Int4 | Type::Int8 | Type::Oid)
    {
        return None;
    }
    let (x, y) = (integer_column(a)?, integer_column(b)?);
    let (l, r) = if x < y { (x, y) } else { (y, x) };
    if l >= width || r < width {
        return None;
    }
    Some((l, r - width))
}

// Text and name keys use exact string equality. Keep full joins and
// membership probes on their original integer-only key path.
fn probe_pair(on: &Bound, width: usize) -> Option<(usize, usize)> {
    if let Kind::Binary(op, a, b) = &on.kind {
        if op == "=" && a.ty == b.ty && matches!(a.ty, Type::Text | Type::Name) {
            if let (Kind::Column(x), Kind::Column(y)) = (&a.kind, &b.kind) {
                let (l, r) = (*x.min(y), *x.max(y));
                if l < width && r >= width {
                    return Some((l, r - width));
                }
            }
        }
    }
    equality_pair(on, width)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ProbeValue<'a> {
    Number(i64),
    Text(&'a str),
}

#[derive(Clone, Copy)]
struct JoinKey(usize, Option<usize>);

impl JoinKey {
    fn extract(self, row: &[Value]) -> Option<(ProbeValue<'_>, Option<i64>)> {
        let integer = |i: usize| match row[i] {
            Value::Integer(n) => Some(n),
            Value::Procedure(oid)
            | Value::Relation(oid)
            | Value::Namespace(oid)
            | Value::TypeOid(oid) => Some(i64::from(oid)),
            _ => None,
        };
        Some((
            match &row[self.0] {
                Value::Text(s) => ProbeValue::Text(s),
                _ => ProbeValue::Number(integer(self.0)?),
            },
            match self.1 {
                Some(i) => Some(integer(i)?),
                None => None,
            },
        ))
    }
}

#[derive(Clone, Copy)]
enum JoinProbe {
    Direct(JoinKey),
    Any(usize, usize),
}

fn membership_pair(on: &Bound, width: usize) -> Option<(usize, usize)> {
    let Kind::ScalarArray(plan) = &on.kind else {
        return None;
    };
    let (Kind::Column(array), Kind::Column(scalar)) = (&plan.array.kind, &plan.left.kind) else {
        return None;
    };
    if plan.all
        || *array >= width
        || *scalar < width
        || plan.left.ty != Type::Int2
        || !matches!(
            plan.array.ty,
            Type::Scalar(super::discovery::Kind::Int2Vector)
                | Type::Array(super::array::Element::Int2)
        )
        || !matches!(&plan.comparison.kind, Kind::Binary(op, _, _) if op == "=")
    {
        return None;
    }
    Some((*array, *scalar - width))
}

fn equality_keys(on: &Bound, width: usize) -> Option<(JoinProbe, JoinKey)> {
    if let Some((l, r)) = probe_pair(on, width) {
        return Some((JoinProbe::Direct(JoinKey(l, None)), JoinKey(r, None)));
    }
    let Kind::Binary(op, a, b) = &on.kind else {
        return None;
    };
    if op != "and" {
        return None;
    }
    // A trailing integer-literal equality is infallible. Recheck the
    // complete ON condition for every candidate found by the earlier keys.
    if predicate::integer_literal(b).is_some() {
        return equality_keys(a, width);
    }
    if let Kind::In(plan) = &b.kind {
        if matches!(plan.left.kind, Kind::Column(_))
            && plan.left.ty == Type::Char
            && plan
                .groups
                .iter()
                .flat_map(|g| &g.values)
                .all(|v| matches!(v.kind, Kind::Literal(_)))
        {
            return equality_keys(a, width);
        }
    }
    // Skipping candidates must never suppress an error or change volatile evaluation.
    let safe_operand = |expr: &Bound| {
        integer_column(expr).is_some()
            || matches!(expr.kind, Kind::Literal(Value::Integer(_) | Value::Text(_)))
            // An absent element yields NULL. Both operands are side-effect free.
            || matches!(&expr.kind,Kind::Binary(op, array, index) if op=="[]"
                && matches!(array.kind,Kind::Column(_))
                && matches!(array.ty,Type::Array(_))
                && matches!(index.kind,Kind::Literal(Value::Integer(_))))
    };
    for (first, other) in [(a, b), (b, a)] {
        if let (Some((l, r)), Some((x, y))) =
            (probe_pair(first, width), equality_pair(other, width))
        {
            return Some((JoinProbe::Direct(JoinKey(l, Some(x))), JoinKey(r, Some(y))));
        }
        if let Some((l, r)) = equality_pair(first, width) {
            if let Some((array, scalar)) = membership_pair(other, width) {
                return Some((JoinProbe::Any(l, array), JoinKey(r, Some(scalar))));
            }
            if let Kind::Binary(op, x, y) = &other.kind {
                if matches!(op.as_str(), "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=")
                    && safe_operand(x)
                    && safe_operand(y)
                    && x.ty == y.ty
                    && matches!(
                        x.ty,
                        Type::Int2 | Type::Int4 | Type::Int8 | Type::Oid | Type::Text | Type::Name
                    )
                {
                    return Some((JoinProbe::Direct(JoinKey(l, None)), JoinKey(r, None)));
                }
            }
        }
    }
    None
}

// Probe a leading equality without moving any fallible or volatile expressions.
fn plan_comma_join(plan: &mut PreparedSelect<'_>) {
    if plan.plans.len() >= 3 {
        predicate::plan_chain(plan);
        return;
    }
    let [left, right] = plan.plans.as_slice() else {
        return;
    };
    let (SourceKind::Table(a, _), SourceKind::Table(b, _)) = (&left.kind, &right.kind) else {
        return;
    };
    if a.rows.len().saturating_mul(b.rows.len()) <= MAX_ROWS {
        return;
    }
    let Some(filter) = &plan.filter else { return };
    let Some((key, residual)) = predicate::comma_key(filter) else {
        return;
    };
    let Some((l, r)) = probe_pair(key, left.columns.len()) else {
        return;
    };
    // NULL AND expr can still evaluate expr. Do not skip those pairs.
    if residual
        && (a.rows.iter().any(|row| row[l] == Value::Null)
            || b.rows.iter().any(|row| row[r] == Value::Null))
    {
        return;
    }
    let key = predicate::secondary_key(filter, left.columns.len(), l, r, &a.rows, &b.rows)
        .map(|second| Bound {
            ty: Type::Bool,
            kind: Kind::Binary(
                "and".into(),
                Box::new(key.clone()),
                Box::new(second.clone()),
            ),
            label: "?column?".into(),
        })
        .unwrap_or_else(|| key.clone());
    let columns = left.columns.iter().chain(&right.columns).cloned().collect();
    let right = plan.plans.pop().unwrap();
    let left = plan.plans.pop().unwrap();
    plan.plans.push(SourcePlan {
        columns,
        kind: SourceKind::Join(
            Box::new(left),
            Box::new(right),
            key,
            super::parser::JoinType::Inner,
        ),
    });
}

fn join_rows(
    left: Vec<Vec<Value>>,
    right: &[Vec<Value>],
    on: Option<&Bound>,
    parameters: &[Value],
    null_columns: Option<usize>,
    context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    let mut left = left;
    if null_columns.is_none() {
        if let Some((i, n)) = on.and_then(predicate::integer_literal) {
            if left.first().is_some_and(|row| i < row.len()) {
                left.retain(|row| row[i] == Value::Integer(n));
            }
        }
    }
    let right_count = if null_columns.is_some() {
        right.len().max(1)
    } else {
        right.len()
    };
    let mut buckets = BTreeMap::<_, Vec<usize>>::new();
    let mut scan = Vec::new();
    let mut key = None;
    if left.len().saturating_mul(right_count) > MAX_ROWS {
        let exceeded = || limit("cross join row limit exceeded");
        if left.len() > MAX_ROWS || right.len() > MAX_ROWS {
            return Err(exceeded());
        }
        let (l, r) = on
            .and_then(|expr| equality_keys(expr, left[0].len()))
            .ok_or_else(exceeded)?;
        key = Some(l);
        for (i, row) in right.iter().enumerate() {
            if let Some(n) = r.extract(row) {
                buckets.entry(n).or_default().push(i);
            }
        }
    } else if !left.is_empty() {
        scan.extend(0..right.len());
    }
    let mut joined = Vec::new();
    let mut examined = 0;
    let mut probes = 0;
    let mut bytes = 0;
    for left in left {
        let mut matched = false;
        let candidates = match key {
            Some(JoinProbe::Any(group, array)) => {
                scan.clear();
                if let Value::Integer(group) = left[group] {
                    let vector;
                    let values = match &left[array] {
                        Value::Null => &[][..],
                        Value::Array(a) => &a.values[..],
                        Value::Scalar(_, text) => {
                            vector = super::discovery::vector_values(text)?;
                            &vector[..]
                        }
                        _ => return Err(limit("invalid membership join operand")),
                    };
                    probes += values.len();
                    if probes > MAX_ROWS {
                        return Err(limit("membership join probe limit exceeded"));
                    }
                    // ANY matches each right row once, even with repeated keys.
                    let mut seen = BTreeSet::new();
                    for value in values {
                        if let Value::Integer(n) = value {
                            if seen.insert(*n) {
                                if let Some(indices) =
                                    buckets.get(&(ProbeValue::Number(group), Some(*n)))
                                {
                                    scan.extend_from_slice(indices);
                                }
                            }
                        }
                    }
                    scan.sort_unstable();
                }
                scan.as_slice()
            }
            Some(JoinProbe::Direct(i)) => match i.extract(&left) {
                Some(n) => buckets.get(&n).map_or(&[][..], Vec::as_slice),
                _ => &[],
            },
            None => scan.as_slice(),
        };
        examined += candidates.len().max(usize::from(null_columns.is_some()));
        if examined > MAX_ROWS {
            return Err(limit("cross join row limit exceeded"));
        }
        for &index in candidates {
            let mut row = left.clone();
            row.extend(right[index].clone());
            // Bound candidate work, not only retained matches; restrictive ON cannot bypass the budget.
            bytes += row.iter().map(Value::bytes).sum::<usize>();
            if bytes > MAX_BYTES {
                return Err(limit("cross join memory limit exceeded"));
            }
            if let Some(on) = on {
                if bind::evaluate(on, &row, parameters, context)? != Value::Bool(true) {
                    continue;
                }
            }
            matched = true;
            joined.push(row);
        }
        if let (false, Some(columns)) = (matched, null_columns) {
            let mut row = left;
            row.extend(std::iter::repeat_n(Value::Null, columns));
            bytes += row.iter().map(Value::bytes).sum::<usize>();
            if bytes > MAX_BYTES {
                return Err(limit("cross join memory limit exceeded"));
            }
            joined.push(row);
        }
    }
    Ok(joined)
}

fn source_rows(
    plan: &SourcePlan<'_>,
    depth: usize,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    if depth > 64 {
        return Err(limit("join nesting limit exceeded"));
    }
    match &plan.kind {
        SourceKind::Table(table, _) => Ok(table.rows.to_vec()),
        SourceKind::Heap(table, _, count) => Ok(heap::rows(table, count.as_deref())),
        SourceKind::Sample(sample) => sample.rows(&[], parameters, context),
        SourceKind::Inherited(parts) => inheritance::rows(parts),
        SourceKind::FullUsing(a, b, l, r) => join_using::full(a, b, *l, *r, parameters, context),
        SourceKind::Recursive(plan) => plan.rows(parameters, context),
        SourceKind::Working => Ok(context
            .working_rows
            .ok_or_else(|| SqlError::new("XX000", "missing recursive input"))?
            .to_vec()),
        SourceKind::Derived(inner, scalar) => {
            let mut rows = Vec::new();
            inner.visit_rows(parameters, context, &mut |row| {
                if *scalar && !rows.is_empty() {
                    return Err(SqlError::new(
                        "21000",
                        "more than one row returned by a subquery used as an expression",
                    ));
                }
                if rows.len() == MAX_ROWS {
                    return Err(limit("derived row limit exceeded"));
                }
                rows.push(row.to_vec());
                Ok(true)
            })?;
            if *scalar && rows.is_empty() {
                rows.push(vec![Value::Null; plan.columns.len()]);
            }
            Ok(rows)
        }
        SourceKind::View(_) => Err(SqlError::new(
            "0A000",
            "view source requires a stopping scan",
        )),
        SourceKind::NumaAllocations => Err(SqlError::new(
            "XX000",
            "libnuma initialization failed or NUMA is not supported on this platform",
        )),
        SourceKind::PartitionLookup(arg, classes, parents, tree) => {
            let mut rows = partition_lookup::rows(
                bind::evaluate(arg, &[], parameters, context)?,
                classes,
                parents,
                *tree,
            )?;
            if plan.columns.len() == if *tree { 5 } else { 2 } {
                for (i, row) in rows.iter_mut().enumerate() {
                    row.push(Value::Integer((i + 1) as i64))
                }
            }
            Ok(rows)
        }
        SourceKind::LateralValues(_) => {
            Err(SqlError::new("0A000", "unsupported lateral VALUES source"))
        }
        SourceKind::LateralSeries(_) => {
            Err(SqlError::new("0A000", "series requires a preceding input"))
        }
        SourceKind::Series(args) => series::rows(args, parameters, context),
        SourceKind::TableFunction(function) => function.rows(&[], parameters, context),
        SourceKind::Join(left, right, on, join_type) => {
            if matches!(join_type, super::parser::JoinType::Full) {
                return predicate::full_join(left, right, on, parameters, context);
            }
            if matches!(join_type, super::parser::JoinType::Left)
                && matches!(on.kind, Kind::Literal(Value::Bool(false)))
                && matches!(right.kind, SourceKind::Table(..))
            {
                let left = source_rows(left, depth + 1, parameters, context)?;
                if let SourceKind::Table(table, _) = &right.kind {
                    if left.len().saturating_mul(table.rows.len()) > MAX_ROWS {
                        return Err(limit("cross join row limit exceeded"));
                    }
                }
                return join_rows(
                    left,
                    &[],
                    None,
                    parameters,
                    Some(right.columns.len()),
                    context,
                );
            }
            let null_columns =
                matches!(join_type, super::parser::JoinType::Left).then_some(right.columns.len());
            let left = source_rows(left, depth + 1, parameters, context)?;
            if matches!(join_type, super::parser::JoinType::Cross)
                && let SourceKind::TableFunction(
                    function @ table_function::Plan { lateral: true, .. },
                ) = &right.kind
            {
                return function.expand(left, parameters, context);
            }
            let right = source_rows(right, depth + 1, parameters, context)?;
            // Keep the smaller input in the inner loop for a Cartesian product.
            // Restore SQL column order after swapping the physical inputs.
            if matches!(join_type, super::parser::JoinType::Cross)
                && matches!(on.kind, Kind::Literal(Value::Bool(true)))
                && left.len() <= right.len()
            {
                let width = right.first().map_or(0, Vec::len);
                let mut rows = join_rows(right, &left, None, parameters, None, context)?;
                for row in &mut rows {
                    row.rotate_left(width);
                }
                return Ok(rows);
            }
            join_rows(left, &right, Some(on), parameters, null_columns, context)
        }
    }
}

fn scan_rows<'a>(
    plans: &[SourcePlan<'a>],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Cow<'a, [Vec<Value>]>> {
    if let [
        SourcePlan {
            kind: SourceKind::Table(table, _),
            ..
        },
    ] = plans
    {
        let rows = &table.rows;
        // Keep the candidate budget charged before filters or early LIMIT exits,
        // just as the generic join path does, without copying stored values.
        if rows.len() > MAX_ROWS {
            return Err(limit("cross join row limit exceeded"));
        }
        let mut bytes = 0usize;
        for value in rows.iter().flatten() {
            bytes = bytes
                .checked_add(value.bytes())
                .filter(|bytes| *bytes <= MAX_BYTES)
                .ok_or_else(|| limit("cross join memory limit exceeded"))?;
        }
        return Ok(Cow::Borrowed(rows));
    }
    if let [
        plan @ SourcePlan {
            kind: SourceKind::Join(_, _, _, super::parser::JoinType::Full),
            ..
        },
    ] = plans
    {
        return Ok(Cow::Owned(source_rows(plan, 0, parameters, context)?));
    }
    // Use the smaller stored input as the materialized inner of a cross join.
    // Restore the original column slots before evaluating bound expressions.
    if let [left, right] = plans {
        if let (SourceKind::Table(a, _), SourceKind::Table(b, _)) = (&left.kind, &right.kind) {
            if a.rows.len() < b.rows.len() {
                let mut rows = join_rows(
                    source_rows(right, 0, parameters, context)?,
                    &source_rows(left, 0, parameters, context)?,
                    None,
                    parameters,
                    None,
                    context,
                )?;
                for row in &mut rows {
                    row.rotate_left(right.columns.len());
                }
                return Ok(Cow::Owned(rows));
            }
        }
    }
    let mut rows = vec![vec![]];
    for plan in plans {
        if let SourceKind::TableFunction(function @ table_function::Plan { lateral: true, .. }) =
            &plan.kind
        {
            rows = function.expand(rows, parameters, context)?;
            continue;
        }
        if let SourceKind::Sample(sample) = &plan.kind {
            if sample.projection != sample::Projection::Direct {
                rows = sample.expand(rows, parameters, context)?;
                continue;
            }
        }
        if let SourceKind::Derived(inner, false) = &plan.kind
            && !inner.outer_parameters.is_empty()
        {
            rows = lateral_spatial::expand(inner, rows, context)?;
            continue;
        }
        if let SourceKind::LateralValues(values) = &plan.kind {
            rows = lateral_values::expand(values, rows, parameters, context)?;
            continue;
        }
        if let SourceKind::LateralSeries(args) = &plan.kind {
            rows = series::expand(args, rows, parameters, context)?;
            continue;
        }
        rows = join_rows(
            rows,
            &source_rows(plan, 0, parameters, context)?,
            None,
            parameters,
            None,
            context,
        )?;
    }
    Ok(Cow::Owned(rows))
}

// This plan borrows its catalog and cannot outlive the immutable catalog view.
// Protocol-level prepared statement retention and invalidation are separate work.
pub(super) struct PreparedSelect<'a> {
    row_scan: Option<partition_row::Scan>,
    lookup_catalog: Option<&'a Catalog>,
    xip: Option<u16>,
    outer_parameters: Vec<(usize, Type)>,
    union: Option<Box<union::Tail<'a>>>,
    window: Option<window::Plan>,
    distinct_on: Option<distinct_on::Keys>,
    memberships: Vec<PreparedSelect<'a>>,
    relations: super::regclass::RelationNames,
    parameter_types: Vec<Type>,
    plans: Vec<SourcePlan<'a>>,
    filter: Option<Bound>,
    aggregates: Vec<aggregate::Plan>,
    cube: bool,
    group_by: Vec<Bound>,
    having: Option<Bound>,
    projections: Vec<Bound>,
    order: Vec<(super::order::Key, bool)>,
    offset: Option<Bound>,
    count: Option<Bound>,
    with_ties: bool,
    distinct: bool,
}

#[cfg(test)]
pub(super) fn prepare_select(select: Select, catalog: &Catalog) -> Result<PreparedSelect<'_>> {
    prepare_select_with_parameters(select, catalog, &[])
}

#[cfg(test)]
pub(super) fn prepare_select_with_parameters<'a>(
    select: Select,
    catalog: &'a Catalog,
    parameter_types: &[Type],
) -> Result<PreparedSelect<'a>> {
    prepare_select_with_parameters_with_context(
        select,
        catalog,
        parameter_types,
        BindingContext::default(),
    )
}

pub(super) fn prepare_select_with_parameters_with_context<'a>(
    mut select: Select,
    catalog: &'a Catalog,
    parameter_types: &[Type],
    binding: BindingContext,
) -> Result<PreparedSelect<'a>> {
    super::regclass::resolve_select(&mut select, &catalog.relation_names(), binding.search_path)?;
    super::parameters::resolve(&mut select, parameter_types)?;
    prepare_select_bound(select, catalog, parameter_types, None, binding)
}

#[cfg(test)]
pub(super) fn prepare_select_with_inferred_parameters<'a>(
    select: Select,
    catalog: &'a Catalog,
    initial_types: &[Type],
) -> Result<PreparedSelect<'a>> {
    prepare_select_with_inferred_parameters_with_context(
        select,
        catalog,
        initial_types,
        BindingContext::default(),
    )
}

pub(super) fn prepare_select_with_inferred_parameters_with_context<'a>(
    mut select: Select,
    catalog: &'a Catalog,
    initial_types: &[Type],
    binding: BindingContext,
) -> Result<PreparedSelect<'a>> {
    super::regclass::resolve_select(&mut select, &catalog.relation_names(), binding.search_path)?;
    let context = super::inference::attach(&mut select, initial_types)?;
    prepare_select_bound(select, catalog, initial_types, Some(context), binding)
}

fn prepare_select_bound<'a>(
    select: Select,
    catalog: &'a Catalog,
    parameter_types: &[Type],
    inference: Option<std::sync::Arc<super::inference::Context>>,
    binding: BindingContext,
) -> Result<PreparedSelect<'a>> {
    if !select.unions.is_empty() {
        return union::prepare(select, catalog, parameter_types, inference, binding);
    }
    prepare_select_arm(select, catalog, parameter_types, inference, binding, false)
}

fn prepare_select_arm<'a>(
    mut select: Select,
    catalog: &'a Catalog,
    parameter_types: &[Type],
    inference: Option<std::sync::Arc<super::inference::Context>>,
    binding: BindingContext,
    union_arm: bool,
) -> Result<PreparedSelect<'a>> {
    super::parser::validate_select_enum_references(&select, catalog.enum_types())?;
    for ty in parameter_types {
        if !catalog.enum_type_valid(*ty) {
            return Err(SqlError::new("42704", "parameter enum type does not exist"));
        }
    }
    let mut binding = binding.with_enums(catalog.enum_types());
    binding.routines = Some(&catalog.routines);
    binding.database = Some(&catalog.database_name);
    table_function::expand_integer_target(&mut select, binding);
    let mut columns = Vec::new();
    let mut qualifiers = BTreeSet::new();
    let mut aliases = BTreeMap::new();
    let mut originals = BTreeSet::new();
    let mut plans = Vec::new();
    let mut visible = Vec::new();
    let mut count = tid_plan::lateral(&mut select, catalog, binding.search_path)?;
    let need_tid = count.is_some()
        || select.sources.len() == 1 && heap::needed(&mut select, &["ctid", "cmin"])?;
    let need_tableoid = matches!(
        select.sources.as_slice(),
        [Source::Table(..) | Source::Only(..)]
    ) && heap::needed(&mut select, &["tableoid"])?;
    let mut system = BTreeSet::new();
    let single_heap = matches!(
        select.sources.as_slice(),
        [Source::Table(..) | Source::Only(..)]
    );
    for source in std::mem::take(&mut select.sources) {
        let (mut plan, mut indices) = match source {
            Source::TableFunction(
                super::parser::TableFunction::Routine(name),
                args,
                alias,
                labels,
            ) if binding.search_path.public_visible(None)
                && let Some(oid) = catalog.routines.resolve_signature(
                    "public",
                    &name,
                    &vec![Type::Text; args.len()],
                )
                && let definition = &catalog.routines.definitions[&oid]
                && let Some(sig) = definition.sql.as_ref().filter(|s| s.setof)
                && let Some(format) = super::parser::local_sql::Formatted::parse(definition)? =>
            {
                let plan = table_function::formatted(
                    &format,
                    sig,
                    args,
                    (alias, labels),
                    catalog,
                    &mut qualifiers,
                    binding,
                )?;
                let indices = (0..plan.columns.len()).collect();
                (plan, indices)
            }
            Source::TableFunction(function, args, alias, labels) => {
                add_qualifier(&mut qualifiers, &alias)?;
                let plan = table_function::plan(
                    function, args, alias, labels, &columns, binding, catalog,
                )?;
                let indices = (0..plan.columns.len()).collect();
                (plan, indices)
            }
            Source::Derived(query, alias, super::parser::DerivedMode::Lateral, labels)
                if matches!(query.sources.as_slice(), [Source::Sample(..)])
                    && !columns.is_empty() =>
            {
                if let Some(alias) = &alias {
                    add_qualifier(&mut qualifiers, alias)?;
                }
                let plan = sample::lateral(
                    *query,
                    alias,
                    labels,
                    &columns,
                    BindingContext {
                        visible_columns: Some(&visible),
                        ..binding
                    },
                    catalog,
                )?;
                let indices = (0..plan.columns.len()).collect();
                (plan, indices)
            }
            Source::Derived(mut query, alias, super::parser::DerivedMode::Lateral, labels)
                if parameter_types.is_empty()
                    && !columns.is_empty()
                    && matches!(query.sources.as_slice(), [Source::Table(..)]) =>
            {
                let probes = correlated::outer_parameters(
                    &mut query, catalog, &columns, &aliases, binding, 0, true,
                )?;
                if probes.is_empty() {
                    return Err(SqlError::new("0A000", "unsupported LATERAL source"));
                }
                let mut plan = bind_derived(
                    *query,
                    alias,
                    super::parser::DerivedMode::Table,
                    labels,
                    catalog,
                    &mut qualifiers,
                    binding,
                )?;
                let SourceKind::Derived(inner, _) = &mut plan.kind else {
                    unreachable!()
                };
                inner.outer_parameters = probes;
                let indices = (0..plan.columns.len()).collect();
                (plan, indices)
            }
            Source::Derived(query, alias, super::parser::DerivedMode::LateralValues, labels) => {
                let mut query = *query;
                lateral_values::expand_stars(&mut query, &columns, &qualifiers, &system)?;
                if let Some(alias) = &alias {
                    add_qualifier(&mut qualifiers, alias)?;
                }
                let plan = lateral_values::plan(query, alias, labels, &columns, binding)?;
                let indices = (0..plan.columns.len()).collect();
                (plan, indices)
            }
            Source::Series(alias, args)
                if !columns.is_empty()
                    && args
                        .iter()
                        .any(|expr| bind::variable_position(expr).is_some()) =>
            {
                add_qualifier(&mut qualifiers, &alias)?;
                (series::plan(alias, args, &columns, binding)?, vec![0])
            }
            source => bind_source_columns(
                source,
                catalog,
                &mut qualifiers,
                &mut aliases,
                &mut originals,
                0,
                binding,
            )?,
        };
        catalog_system_columns(&plan, columns.len(), &mut system);
        if let SourceKind::Join(a, b, ..) = &plan.kind {
            for (base, child) in [(columns.len(), a), (columns.len() + a.columns.len(), b)] {
                if let SourceKind::Heap(table, ..) = child.kind {
                    system.insert(base + table.columns.len());
                }
            }
        }
        if need_tableoid
            && (matches!(&plan.kind, SourceKind::Inherited(_))
                || matches!(&plan.kind, SourceKind::Table(_, key) if catalog.tables.contains_key(key)))
            && !plan.columns.iter().any(|c| c.name == "tableoid")
        {
            let slot = plan.columns.len();
            inheritance::with_tableoid(&mut plan, catalog)?;
            system.insert(slot);
            indices.push(slot);
        }
        if need_tid {
            if let SourceKind::Table(table, name) = &plan.kind {
                if (catalog.tables.contains_key(name)
                    || (catalog.temporary.is_none()
                        && super::catalog_fk_data::TABLES
                            .iter()
                            .any(|(relation, _)| name == relation)))
                    && !table.columns.iter().any(|c| c.name == "ctid")
                {
                    let slot = plan.columns.len();
                    system.insert(slot);
                    let qualifier = plan.columns.first().and_then(|c| c.qualifier.clone());
                    plan.columns.push(heap::system_column(qualifier.clone()));
                    if catalog.temporary.is_some() {
                        plan.columns.push(Column {
                            qualifier,
                            name: "cmin".into(),
                            ty: command_ids::CID,
                        });
                        system.insert(slot + 1);
                        indices.push(slot + 1);
                    }
                    indices.push(slot);
                    if let Some(count) = &count {
                        add_qualifier(
                            &mut qualifiers,
                            count.output.qualifier.as_deref().expect("lateral alias"),
                        )?;
                        indices.push(plan.columns.len());
                        plan.columns.push(count.output.clone());
                    }
                    plan.kind = SourceKind::Heap(table, name.clone(), count.take());
                }
            }
        }
        if columns.len() + plan.columns.len() > MAX_SOURCE_COLUMNS
            && !(single_heap
                && matches!(plan.kind, SourceKind::Table(..) | SourceKind::Heap(..))
                && plan.columns.len() <= MAX_HEAP_COLUMNS + 3)
        {
            return Err(limit("cross join column limit exceeded"));
        }
        visible.extend(indices.into_iter().map(|i| i + columns.len()));
        columns.extend(plan.columns.clone());
        plans.push(plan);
    }
    if count.is_some() {
        return Err(SqlError::new(
            "0A000",
            "LATERAL requires a native outer table",
        ));
    }
    correlated::resolve_exists(
        &mut select,
        catalog,
        &columns,
        &visible,
        binding.search_path,
    )?;
    let mut memberships = Vec::new();
    let mut types = Vec::new();
    let mut correlations = BTreeMap::new();
    let mut scalar_filters = BTreeMap::new();
    let mut filter_slots = BTreeSet::new();
    if let Some(filter) = &mut select.filter {
        view_query::expressions(filter, &mut |expr| {
            if let super::parser::ExprKind::ScalarSelect(slot) = expr.kind {
                filter_slots.insert(slot);
            }
            Ok(())
        })?;
    }
    for (slot, mut query) in std::mem::take(&mut select.memberships)
        .into_iter()
        .enumerate()
    {
        let array = select
            .items
            .iter()
            .any(|item| matches!(item, Item::ArraySelect(i, ..) if *i == slot));
        let scalar = select.items.iter().any(|item| {
            matches!(item, Item::Expr(Expr { kind: super::parser::ExprKind::ScalarSelect(i), .. }, _) if *i == slot)
        });
        // A scalar nested in CASE, like one in WHERE, cannot use
        // the dedicated top-level scalar projection path.
        let filter_scalar = filter_slots.contains(&slot);
        let parameterized = filter_scalar || !scalar && query.exists_keys.is_none();
        let outer_parameters = if filter_scalar
            || query.exists_keys == Some(0) && query.filter.is_some()
            || !array
                && query.exists_keys.is_none()
                && select
                    .items
                    .iter()
                    .any(|item| correlated::scalar_slot(item, slot))
        {
            correlated::outer_parameters(
                &mut query,
                catalog,
                &columns,
                &aliases,
                binding,
                parameter_types.len(),
                parameterized,
            )?
        } else {
            vec![]
        };
        if array {
            correlations.insert(slot, membership::decorrelate(&mut query)?);
        } else if scalar && outer_parameters.is_empty() {
            if let Some(outer) = membership::group_json(&mut query)? {
                correlations.insert(slot, outer);
            } else if let Some(filter) = correlated::extract(&mut query)? {
                scalar_filters.insert(slot, filter);
            }
        }
        let probe = query.array_probe;
        let exists_keys = query.exists_keys;
        let mut inner = prepare_select_bound(query, catalog, parameter_types, None, binding)?;
        inner.outer_parameters = outer_parameters;
        let width = if probe || correlations.contains_key(&slot) {
            2
        } else {
            1
        };
        if let Some(keys) = exists_keys {
            // Bind all targets for diagnostics, but EXISTS never evaluates their values.
            if keys > 0 && !inner.aggregates.is_empty() {
                return Err(SqlError::new(
                    "0A000",
                    "correlated aggregate EXISTS is not supported",
                ));
            }
            if inner.distinct && inner.offset.is_some() {
                return Err(SqlError::new(
                    "0A000",
                    "DISTINCT EXISTS with OFFSET is not supported",
                ));
            }
            inner.order.clear();
            inner.distinct = false;
            inner.projections = inner.projections.split_off(inner.projections.len() - keys);
            if inner.filter.as_ref().is_some_and(bind::volatile)
                || inner.projections.iter().any(bind::volatile)
            {
                return Err(SqlError::new(
                    "0A000",
                    "volatile EXISTS predicates are not supported",
                ));
            }
        } else if inner.projections.len() != width
            && (array || scalar || probe || inner.projections.is_empty())
        {
            return Err(SqlError::new("42601", "subquery has too many columns"));
        }
        types.push(inner.projections.iter().map(|p| p.ty).collect());
        inner.relations = Default::default();
        memberships.push(inner);
    }
    let binding = BindingContext {
        membership_types: &types,
        ..binding
    };
    row_target::expand(
        &mut select,
        &mut columns,
        &mut plans,
        catalog,
        binding,
        &aliases,
    )?;
    let binding = BindingContext {
        scalar_sources: &table_function::scalar_sources(&plans),
        visible_columns: (visible.len() != columns.len()).then_some(visible.as_slice()),
        ..binding
    };
    if plans.is_empty()
        && select.filter.is_none()
        && select
            .items
            .iter()
            .any(|i| matches!(i,Item::Expr(e,_) if project_set::nested(e)))
    {
        let lower = project_set::bind_targets(
            true,
            &mut [],
            &mut select.items,
            &mut [],
            &mut columns,
            &aliases,
            binding,
        )?;
        plans.push(table_function::targets(lower, None, false)?);
    }
    let cube = grouping::extract_cube(&mut select.group_by)?;
    let expansions = project_set::bind_targets(
        false,
        &mut select.group_by,
        &mut select.items,
        &mut select.order,
        &mut columns,
        &aliases,
        binding,
    )?;
    let binding = BindingContext {
        visible_columns: (visible.len() != columns.len()).then_some(visible.as_slice()),
        ..binding
    };
    let row_scan = partition_row::prune(catalog, &mut plans, &mut select.filter)?;
    let bind_filter = || {
        select
            .filter
            .as_ref()
            .map(|e| {
                bind::bind_with_aliases(e, &columns, &aliases, binding).and_then(bind::boolean_expr)
            })
            .transpose()
    };
    let mut filter = if inference.is_none() {
        bind_filter()?
    } else {
        None
    };
    let mut aggregates = Vec::new();
    let mut window = None;
    let mut unordered = Vec::new();
    let mut partitioned_sum = None;
    let mut window_arithmetic = false;
    let mut projections: Vec<Bound> = Vec::new();
    let mut positions = Vec::new();
    for item in select.items {
        let position = match &item {
            Item::Expr(expr, _) => bind::variable_position(expr),
            _ => None,
        };
        match item {
            Item::Expr(
                Expr {
                    kind: super::parser::ExprKind::Call(name, args),
                    ..
                },
                alias,
            ) if matches!(name.as_str(), "\0lag_plain" | "\0count_plain") => {
                let lag = name == "\0lag_plain";
                unordered.push((projections.len(), lag));
                let value = if lag {
                    let value = bind::bind_with_aliases(&args[0], &columns, &aliases, binding)?;
                    Bound {
                        ty: value.ty,
                        kind: Kind::Lag(Box::new(value)),
                        label: alias.unwrap_or_else(|| "lag".into()),
                    }
                } else {
                    Bound {
                        ty: Type::Int8,
                        kind: Kind::RowNumber,
                        label: alias.unwrap_or_else(|| "count".into()),
                    }
                };
                projections.push(value);
            }
            Item::Expr(
                Expr {
                    kind: super::parser::ExprKind::Call(name, args),
                    ..
                },
                alias,
            ) if name == "\0sum_counts" => {
                if partitioned_sum.is_some() {
                    return Err(SqlError::new(
                        "0A000",
                        "multiple partitioned sums are unsupported",
                    ));
                }
                let super::parser::ExprKind::Call(_, inner) = &args[0].kind else {
                    unreachable!()
                };
                let total = aggregate::bind_aggregate(
                    &inner[0],
                    &columns,
                    &aliases,
                    binding,
                    &mut aggregates,
                )?
                .ok_or_else(|| SqlError::new("0A000", "unsupported window aggregate"))?;
                let mut total = bind::coerce(total, Type::Numeric)?;
                total.label = alias.unwrap_or_else(|| "sum".into());
                let key = |expr: &Expr| bind::bind_with_aliases(expr, &columns, &aliases, binding);
                partitioned_sum = Some((projections.len(), key(&args[1])?, key(&args[2])?));
                projections.push(total);
            }
            Item::Lag(input, alias, _, order) => {
                window = Some(order);
                let value = bind::bind_with_aliases(&input, &columns, &aliases, binding)?;
                projections.push(Bound {
                    ty: value.ty,
                    kind: Kind::Lag(Box::new(value)),
                    label: alias.unwrap_or_else(|| "lag".into()),
                });
            }
            Item::RowNumber(alias, _, order) => {
                let rank = order.as_ref().is_some_and(|w| w.rank);
                if order.is_some() {
                    window = order;
                }
                projections.push(Bound {
                    kind: Kind::RowNumber,
                    ty: Type::Int8,
                    label: alias.unwrap_or_else(|| {
                        if rank {
                            "rank".into()
                        } else {
                            "row_number".into()
                        }
                    }),
                });
            }
            Item::Subscripts(query, alias, _) => projections.push(subscripts::bind(
                &query, alias, &columns, &aliases, binding,
            )?),
            Item::Expr(
                Expr {
                    kind: super::parser::ExprKind::ScalarSelect(slot),
                    ..
                },
                alias,
            ) if scalar_filters.contains_key(&slot) => {
                projections.push(correlated::bind_scalar(
                    slot,
                    scalar_filters.remove(&slot).unwrap(),
                    &memberships[slot],
                    alias,
                    &columns,
                    &aliases,
                    binding,
                )?);
            }
            Item::Expr(
                Expr {
                    kind: super::parser::ExprKind::ScalarSelect(slot),
                    ..
                },
                alias,
            ) if correlations.contains_key(&slot) => {
                let outer = &correlations[&slot];
                let key = bind::bind_with_aliases(outer, &columns, &aliases, binding)?;
                let key = membership::bind(
                    key,
                    memberships[slot].projections[1].ty,
                    binding,
                    outer.position,
                )?;
                projections.push(Bound {
                    kind: Kind::GroupedSelect(Box::new(key), slot),
                    ty: types[slot][0],
                    label: alias.unwrap_or_else(|| memberships[slot].projections[0].label.clone()),
                });
            }
            Item::ArraySelect(slot, alias, _) => {
                let key =
                    bind::bind_with_aliases(&correlations[&slot], &columns, &aliases, binding)?;
                let key = membership::bind(
                    key,
                    memberships[slot].projections[1].ty,
                    binding,
                    correlations[&slot].position,
                )?;
                let element = super::array::Element::from_type(types[slot][0])
                    .ok_or_else(|| SqlError::new("0A000", "unsupported ARRAY subquery element"))?;
                projections.push(Bound {
                    kind: Kind::ArraySelect(Box::new(key), slot, element),
                    ty: Type::Array(element),
                    label: alias.unwrap_or_else(|| "array".into()),
                });
            }
            Item::Star(qualifier) => {
                let start = projections.len();
                let known = qualifier
                    .as_ref()
                    .map_or(!plans.is_empty(), |name| qualifiers.contains(name));
                let indices: Vec<_> = match qualifier {
                    Some(q) => columns
                        .iter()
                        .enumerate()
                        .filter_map(|(i, c)| (c.qualifier.as_ref() == Some(&q)).then_some(i))
                        .collect(),
                    None => visible.clone(),
                };
                for index in indices {
                    if system.contains(&index) {
                        continue;
                    }
                    let column = &columns[index];
                    projections.push(Bound {
                        kind: Kind::Column(index),
                        ty: column.ty,
                        label: column.name.clone(),
                    });
                }
                if projections.len() == start && !known {
                    return Err(SqlError::new("42P01", "wildcard has no matching source"));
                }
            }
            Item::Expr(
                Expr {
                    kind: super::parser::ExprKind::Call(name, args),
                    ..
                },
                alias,
            ) if name == "pg_get_viewdef" => {
                let mut bound = view_definition::bind(&args, catalog, binding)?;
                if let Some(alias) = alias {
                    bound.label = alias;
                }
                projections.push(bound);
            }
            Item::Expr(expr, alias) => {
                let mut bound = match aggregate::bind_aggregate(
                    &expr,
                    &columns,
                    &aliases,
                    binding,
                    &mut aggregates,
                )? {
                    Some(total) => total,
                    None => match window::arithmetic(&expr, &columns, &aliases, binding, 0)? {
                        Some(value) => {
                            window_arithmetic = true;
                            value
                        }
                        None => bind::bind_with_aliases(&expr, &columns, &aliases, binding)?,
                    },
                };
                if let Some(alias) = alias {
                    bound.label = alias;
                } else if let Kind::ScalarSelect(slot) = bound.kind {
                    bound
                        .label
                        .clone_from(&memberships[slot].projections[0].label);
                }
                if let Kind::Size(super::functions::Function::ColumnCompression, args) =
                    &mut bound.kind
                    && let Kind::Column(slot) = args[0].kind
                {
                    let [plan] = plans.as_slice() else {
                        return Err(SqlError::new(
                            "0A000",
                            "column compression requires a single heap",
                        ));
                    };
                    let allowed = |table: &Table, index| {
                        toast::compressible(args[0].ty)
                            && !table.external(index)
                            && !table.plain(index)
                    };
                    let eligible = match &plan.kind {
                        SourceKind::Table(t, _) | SourceKind::Heap(t, ..) => allowed(t, slot),
                        SourceKind::Inherited(parts) => {
                            let mut common = None;
                            for part in parts {
                                let policy = part
                                    .indexes
                                    .get(slot)
                                    .is_some_and(|&index| allowed(part.table, index));
                                if common.replace(policy).is_some_and(|p| p != policy) {
                                    return Err(SqlError::new(
                                        "0A000",
                                        "mixed inherited column compression policies are unsupported",
                                    ));
                                }
                            }
                            common.unwrap_or(false)
                        }
                        _ => {
                            return Err(SqlError::new(
                                "0A000",
                                "column compression requires a direct heap attribute",
                            ));
                        }
                    };
                    args.push(Bound {
                        kind: Kind::Literal(Value::Bool(eligible)),
                        ty: Type::Bool,
                        label: String::new(),
                    });
                }
                projections.push(bound);
            }
        }
        positions.resize(projections.len(), position);
    }
    if window_arithmetic
        && (window.is_some() || !expansions.is_empty() || !select.group_by.is_empty())
    {
        return Err(SqlError::new(
            "0A000",
            "row number arithmetic with ordering windows, set expansion or grouping is unsupported",
        ));
    }
    if projections.len()
        > if single_heap {
            MAX_HEAP_COLUMNS
        } else {
            MAX_SOURCE_COLUMNS
        }
    {
        return Err(limit("projection column limit exceeded"));
    }
    if inference.is_some() {
        filter = bind_filter()?;
    }
    let mut having = select
        .having
        .as_ref()
        .map(|expr| {
            let predicate = match aggregate::bind_aggregate(
                expr,
                &columns,
                &aliases,
                binding,
                &mut aggregates,
            )? {
                Some(bound) => bound,
                None => bind::bind_with_aliases(expr, &columns, &aliases, binding)?,
            };
            if !matches!(predicate.ty, Type::Bool | Type::Unknown) {
                return Err(SqlError::new(
                    "42804",
                    format!(
                        "argument of HAVING must be type boolean, not type {}",
                        predicate.ty.display_name()
                    ),
                )
                .at(expr.position));
            }
            bind::boolean_expr(predicate)
        })
        .transpose()?;
    let order: Vec<_> = select
        .order
        .iter()
        .map(|(expr, desc)| {
            let expr = match &expr.kind {
                super::parser::ExprKind::ReverseNullOrder(inner) => inner.as_ref(),
                _ => expr,
            };
            let key = if let Some(total) =
                aggregate::bind_aggregate(expr, &columns, &aliases, binding, &mut aggregates)?
            {
                match projections.iter().position(|p| *p == total) {
                    Some(index) => super::order::Key::Output(index),
                    None => super::order::Key::Expression(total),
                }
            } else {
                super::order::bind(expr, &projections, &columns, &aliases, binding)?
            };
            if let super::order::Key::Output(index) = &key {
                if projections[*index].ty == Type::Unknown {
                    projections[*index] = bind::coerce(projections[*index].clone(), Type::Text)?;
                }
            }
            Ok((key, *desc))
        })
        .collect::<Result<_>>()?;
    let plain_distinct = select.distinct && select.distinct_on.is_empty();
    let mut order = order
        .into_iter()
        .zip(&select.order)
        .map(|((key, desc), (expr, _))| {
            Ok((
                if plain_distinct {
                    key.require_output(expr.position)?
                } else {
                    key
                },
                desc,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    // PostgreSQL matches ORDER BY against target expressions before resolving
    // unknown output literals to text. Early coercion can hide ambiguity.
    if (!union_arm && inference.is_none()) || select.distinct {
        resolve_unknown_projections(&mut projections)?;
    }
    if plain_distinct {
        for expr in &projections {
            // Catalog vectors use canonical space-separated integers for equality.
            if super::discovery::vector_element(expr.ty).is_some() {
                continue;
            }
            super::array_cast::require_concrete(expr.ty)?;
        }
    }
    if let Some(expr) = projections.iter().find(|expr| {
        plain_distinct && matches!(expr.ty, Type::PgNodeTree | Type::Cstring | Type::Json)
    }) {
        return Err(SqlError::new(
            "42883",
            format!(
                "could not identify an equality operator for type {}",
                expr.ty.name()
            ),
        ));
    }
    let distinct_on = distinct_on::bind(
        &select.distinct_on,
        &mut order,
        &projections,
        &columns,
        &aliases,
        binding,
    )?;
    let mut group_by = grouping::bind(&select.group_by, &projections, &columns, &aliases, binding)?;
    if cube {
        let slots = group_by
            .iter()
            .filter_map(|e| {
                if let Kind::Column(i) = e.kind {
                    Some(i)
                } else {
                    None
                }
            })
            .collect::<BTreeSet<_>>();
        if slots.len() != select.group_by.len() || !unordered.is_empty() || window.is_some() {
            return Err(SqlError::new(
                "0A000",
                "CUBE requires distinct simple columns without windows",
            ));
        }
    }
    let mut offset = select
        .offset
        .as_ref()
        .map(|e| bind::pagination_with_aliases(e, &columns, "OFFSET", &aliases, binding))
        .transpose()?;
    let mut count = select
        .limit
        .as_ref()
        .map(|e| bind::pagination_with_aliases(e, &columns, "LIMIT", &aliases, binding))
        .transpose()?;
    if !expansions.is_empty() {
        if columns.len() > MAX_SOURCE_COLUMNS {
            return Err(limit("unnest column limit exceeded"));
        }
        let grouped = !aggregates.is_empty() || !group_by.is_empty() || having.is_some();
        let slots = project_set::grouping_slots(&group_by, columns.len(), expansions.len());
        let after_group = grouped && slots == 0;
        if plans.len() > 1
            || grouped && slots != 0 && slots != expansions.len()
            || having.is_some() && aggregates.is_empty() && group_by.is_empty()
            || window.is_some()
            || projections
                .iter()
                .any(|e| matches!(e.kind, Kind::RowNumber | Kind::Lag(_) | Kind::Txid(..)))
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported unnest projection context",
            ));
        }
        let input_filter = if after_group { None } else { filter.take() };
        plans.push(table_function::targets(
            expansions,
            input_filter,
            after_group,
        )?);
    }
    let parameter_count = parameter_types.len();
    let parameter_types = if let Some(context) = inference.filter(|_| !union_arm) {
        resolve_unknown_projections(&mut projections)?;
        for inner in &mut memberships {
            finish_nested_inference(inner)?;
        }
        for argument in aggregates.iter_mut().flat_map(|plan| plan.arguments()) {
            super::inference::finish(argument)?;
        }
        for projection in projections
            .iter_mut()
            .chain(group_by.iter_mut())
            .chain(&mut having)
        {
            super::inference::finish(projection)?;
        }
        for plan in &mut plans {
            finish_source_inference(plan)?;
        }
        if let Some(filter) = &mut filter {
            super::inference::finish(filter)?;
        }
        for (key, _) in &mut order {
            if let super::order::Key::Expression(expr) = key {
                super::inference::finish(expr)?;
            }
        }
        if let Some(offset) = &mut offset {
            super::inference::finish(offset)?;
        }
        if let Some(count) = &mut count {
            super::inference::finish(count)?;
        }
        context.resolved_types()?
    } else {
        parameter_types.to_vec()
    };
    if having.is_some() || !group_by.is_empty() || !aggregates.is_empty() {
        let checks = projections.iter().zip(positions).chain(
            having
                .iter()
                .map(|e| (e, select.having.as_ref().and_then(bind::variable_position))),
        );
        let ordering =
            order
                .iter()
                .zip(&select.order)
                .filter_map(|((key, _), (expr, _))| match key {
                    super::order::Key::Expression(e) => Some((e, bind::variable_position(expr))),
                    _ => None,
                });
        grouping::validate(&group_by, checks.chain(ordering), &plans, &columns)?;
    }
    if projections.iter().any(|e| matches!(e.kind, Kind::Lag(_)))
        && (!aggregates.is_empty()
            || !group_by.is_empty()
            || having.is_some()
            || plans.iter().any(view_cursor::contains_view)
            || union_arm)
    {
        return Err(SqlError::new(
            "0A000",
            "lag with grouping, views or UNION is unsupported",
        ));
    }
    let window = if let Some((slot, partition, sort)) = partitioned_sum {
        if window.is_some()
            || window_arithmetic
            || !unordered.is_empty()
            || group_by.is_empty()
            || cube
            || union_arm
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported partitioned sum context",
            ));
        }
        Some(window::Plan::partitioned(
            slot,
            &projections,
            &partition,
            &sort,
        )?)
    } else if unordered.is_empty() {
        window
            .map(|order| window::Plan::bind(*order, &projections, &columns, &aliases, binding))
            .transpose()?
    } else {
        if window.is_some()
            || window_arithmetic
            || !aggregates.is_empty()
            || !group_by.is_empty()
            || having.is_some()
            || union_arm
            || plans.iter().any(view_cursor::contains_view)
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported unordered window context",
            ));
        }
        Some(window::Plan::unordered(unordered))
    };
    if parameter_types.len() != parameter_count
        && memberships.iter().any(|m| !m.outer_parameters.is_empty())
    {
        return Err(SqlError::new(
            "0A000",
            "correlated series require declared parameter types",
        ));
    }
    if distinct_on.is_some()
        && (!aggregates.is_empty()
            || !group_by.is_empty()
            || having.is_some()
            || window.is_some()
            || union_arm)
    {
        return Err(SqlError::new(
            "0A000",
            "DISTINCT ON with grouping, windows or UNION is unsupported",
        ));
    }
    if select
        .order
        .iter()
        .any(|(expr, _)| matches!(expr.kind, super::parser::ExprKind::ReverseNullOrder(_)))
    {
        if select.distinct
            || union_arm
            || window.is_some()
            || !group_by.is_empty()
            || !aggregates.is_empty()
        {
            return Err(SqlError::new(
                "0A000",
                "nondefault NULLS ordering requires a simple SELECT",
            ));
        }
        order = super::order::place_nulls(order, &select.order, &projections)?;
    }
    let xip = snapshot_projection(
        &mut projections,
        count.is_some()
            || offset.is_some()
            || select.distinct
            || union_arm
            || !group_by.is_empty()
            || window.is_some()
            || !aggregates.is_empty(),
    )?;
    let mut plan = view_projection::inline(PreparedSelect {
        row_scan,
        lookup_catalog: Some(catalog),
        xip,
        distinct_on,
        outer_parameters: Vec::new(),
        window,
        union: None,
        memberships,
        relations: catalog.relation_names(),
        parameter_types,
        plans,
        filter,
        aggregates,
        cube,
        group_by,
        having,
        projections,
        order,
        offset,
        count,
        distinct: select.distinct,
        with_ties: select.with_ties,
    })?;
    if plan.scalar_result() {
        for projection in &mut plan.projections {
            super::ranges::plan::simplify(projection);
        }
    }
    if let Some(filter) = &mut plan.filter {
        super::ranges::plan::simplify(filter);
    }
    predicate::optimize(&mut plan);
    plan_comma_join(&mut plan);
    view_execution::inherit_parameters(&mut plan);
    Ok(plan)
}

fn snapshot_projection(projections: &mut [Bound], unsupported: bool) -> Result<Option<u16>> {
    let mut xip = None;
    for (index, p) in projections.iter_mut().enumerate() {
        if let Kind::Txid(super::txid::Function::Xip, args) = &mut p.kind {
            let index = u16::try_from(index)
                .map_err(|_| limit("snapshot projection index limit exceeded"))?;
            if xip.replace(index).is_some() || unsupported {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported set returning projection",
                ));
            }
            let label = p.label.clone();
            *p = args.pop().unwrap();
            p.label = label;
        }
    }
    Ok(xip)
}
fn resolve_unknown_projections(projections: &mut [Bound]) -> Result<()> {
    for projection in projections {
        if projection.ty == Type::Unknown {
            *projection = bind::coerce(projection.clone(), Type::Text)?;
        }
    }
    Ok(())
}

fn finish_nested_inference(plan: &mut PreparedSelect<'_>) -> Result<()> {
    for expr in plan
        .projections
        .iter_mut()
        .chain(&mut plan.filter)
        .chain(&mut plan.group_by)
        .chain(&mut plan.having)
        .chain(plan.aggregates.iter_mut().flat_map(|plan| plan.arguments()))
        .chain(&mut plan.offset)
        .chain(&mut plan.count)
    {
        super::inference::finish(expr)?;
    }
    for (key, _) in &mut plan.order {
        if let super::order::Key::Expression(expr) = key {
            super::inference::finish(expr)?;
        }
    }
    for source in &mut plan.plans {
        finish_source_inference(source)?;
    }
    for inner in &mut plan.memberships {
        finish_nested_inference(inner)?;
    }
    if let Some(tail) = &mut plan.union {
        for expr in tail.offset.iter_mut().chain(&mut tail.count) {
            super::inference::finish(expr)?;
        }
        for (_, arm) in &mut tail.arms {
            finish_nested_inference(arm)?;
        }
    }
    Ok(())
}

fn finish_source_inference(source: &mut SourcePlan<'_>) -> Result<()> {
    match &mut source.kind {
        SourceKind::Inherited(..)
        | SourceKind::NumaAllocations
        | SourceKind::Working
        | SourceKind::Heap(..)
        | SourceKind::Table(..) => {}
        SourceKind::Recursive(plan) => {
            finish_nested_inference(&mut plan.seed)?;
            finish_nested_inference(&mut plan.step)?;
        }
        SourceKind::View(_) => {}
        SourceKind::Derived(inner, _) => finish_nested_inference(inner)?,
        SourceKind::Sample(sample) => sample.finish()?,
        SourceKind::FullUsing(a, b, ..) => {
            finish_source_inference(a)?;
            finish_source_inference(b)?;
        }
        SourceKind::PartitionLookup(arg, ..) => super::inference::finish(arg)?,
        SourceKind::LateralValues(rows) => {
            for expr in rows.iter_mut().flatten() {
                super::inference::finish(expr)?;
            }
        }
        SourceKind::Series(args) | SourceKind::LateralSeries(args) => {
            for arg in args {
                super::inference::finish(arg)?;
            }
        }
        SourceKind::TableFunction(function) => {
            if let Some(filter) = &mut function.input_filter {
                super::inference::finish(filter)?;
            }
            for arg in &mut function.args {
                super::inference::finish(arg)?;
            }
        }
        SourceKind::Join(a, b, on, _) => {
            finish_source_inference(a)?;
            finish_source_inference(b)?;
            super::inference::finish(on)?;
        }
    }
    Ok(())
}

impl PreparedSelect<'_> {
    pub(super) fn parameter_types(&self) -> &[Type] {
        &self.parameter_types
    }
    pub(super) fn describe(&self) -> Vec<Column> {
        self.projections
            .iter()
            .enumerate()
            .map(|(i, p)| Column {
                qualifier: None,
                name: p.label.clone(),
                ty: if self.xip.map(usize::from) == Some(i) {
                    if p.ty == super::txid::PG_SNAPSHOT {
                        super::txid::XID8
                    } else {
                        Type::Int8
                    }
                } else {
                    p.ty
                },
            })
            .collect()
    }

    #[cfg(test)]
    pub(super) fn execute(self) -> Result<Output> {
        self.execute_with_parameters(&[])
    }

    #[cfg(test)]
    pub(super) fn execute_with_parameters(self, parameters: &[Value]) -> Result<Output> {
        self.execute_with_context(parameters, EvaluationContext::default())
    }

    pub(super) fn execute_with_context(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Output> {
        let (output, failure) = self.execute_partial(parameters, context);
        match failure {
            Some(error) => Err(error),
            None => Ok(output),
        }
    }

    pub(super) fn execute_partial(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> (Output, Option<SqlError>) {
        let mut rows = Vec::new();
        let mut relations = context.relations.unwrap_or(&self.relations).clone();
        relations.output_path = context.path_text.map(str::to_owned);
        let context = context.with_relations(&relations);
        let result = self.validate_execution(parameters, context).and_then(|()| {
            self.visit_rows(parameters, context, &mut |row| {
                context.check_timeout()?;
                rows.push(row.to_vec());
                Ok(true)
            })
        });
        let failure = result.err();
        let output = Output {
            is_query: true,
            relations,
            columns: self.describe(),
            tag: if failure.is_none() {
                format!("SELECT {}", rows.len())
            } else {
                String::new()
            },
            rows,
        };
        (output, failure)
    }

    fn visit_materialized(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
        consume: &mut dyn FnMut(Vec<Value>) -> Result<bool>,
    ) -> Result<super::regclass::RelationNames> {
        let mut rows = self.materialized_rows(parameters, context)?;
        while let Some(row) = rows.next()? {
            if !consume(row)? {
                break;
            }
        }
        Ok(rows.relations)
    }

    fn validate_execution(&self, parameters: &[Value], context: EvaluationContext) -> Result<()> {
        super::parameters::validate(self.parameter_types(), parameters)?;
        if let Some(catalog) = self.lookup_catalog.filter(|c| !c.unpopulated.is_empty()) {
            catalog.check_populated(self)?;
        }
        let registry = context.enums.unwrap_or(&self.relations.enums);
        for ty in self.parameter_types() {
            if matches!(ty, Type::Halfvec(identity) if !identity.registered(registry)) {
                return Err(SqlError::new(
                    "42704",
                    "halfvec type identity no longer exists",
                ));
            }
            if matches!(ty, Type::Vector(identity) if !identity.registered(registry)) {
                return Err(SqlError::new(
                    "42704",
                    "vector type identity no longer exists",
                ));
            }
        }
        let relations = context.relations.unwrap_or(&self.relations);
        for value in parameters {
            if matches!(value,Value::Hstore(oid, _) if relations.enums.hstore_oid() != Some(*oid)) {
                return Err(SqlError::new("22P02", "invalid hstore parameter identity"));
            }
            if !super::enums::valid_members(value, &relations.enums) {
                return Err(SqlError::new("22P02", "invalid enum parameter identity"));
            }
        }
        Ok(())
    }

    fn materialized_rows<'a>(
        &'a self,
        parameters: &'a [Value],
        context: EvaluationContext<'a>,
    ) -> Result<materialized_select::Rows<'a>> {
        let caller_context = context;
        self.validate_execution(parameters, context)?;
        let Self {
            lookup_catalog: _,
            row_scan: _,
            relations,
            union: _,
            xip: _,
            outer_parameters: _,
            window,
            distinct_on: _,
            memberships: _,
            parameter_types: _,
            plans,
            filter,
            aggregates,
            cube,
            group_by,
            having,
            projections,
            order,
            offset,
            count,
            with_ties,
            distinct,
        } = self;
        let relations = context
            .relations
            .cloned()
            .unwrap_or_else(|| relations.clone());
        let context = context.with_relations(&relations);
        let deferred: Vec<_> = projections
            .iter()
            .enumerate()
            .map(|(index, expr)| {
                !distinct
                    && !order.is_empty()
                    && bind::volatile(expr)
                    && !order
                        .iter()
                        .any(|(key, _)| matches!(key, super::order::Key::Output(i) if *i==index))
            })
            .collect();
        let has_deferred = deferred.iter().any(|value| *value);
        let mut results = Vec::new();
        let offset = page_count(offset.as_ref(), "OFFSET", parameters, context)?.unwrap_or(0);
        let count = page_count(count.as_ref(), "LIMIT", parameters, context)?;
        let mut bytes = relations.bytes();
        if bytes > MAX_BYTES {
            return Err(limit("query relation-name memory limit exceeded"));
        }
        let grouped = having.is_some() || !group_by.is_empty() || !aggregates.is_empty();
        let post_group = grouping::post_group(plans).is_some();
        let routine = distinct_routines::Plan::build(self, context);
        let parallel = parallel_distinct::Plan::build(self, context.scans.execution());
        let plain = distinct_on::plain_order(self, context.scans);
        let unique = distinct_on::Plan::choose(self, context.scans.execution(), &plain);
        let order = unique.as_ref().map_or(order.as_slice(), |p| p.order);
        let table = if window
            .as_ref()
            .is_none_or(|w| w.rank || order.is_empty() && w.spatial_key(projections).is_some())
            && unique.is_none()
        {
            table_plan::Plan::build(self, context.scans)
        } else {
            None
        };
        let physical = if window.is_none() && unique.is_none() {
            series_plan::Plan::build(self, context.scans.hashagg)
        } else {
            None
        };
        let mut groups = physical
            .as_ref()
            .filter(|plan| plan.hash_distinct())
            .map(|_| std::collections::HashSet::new());
        let mut visit = |row: &[Value]| -> Result<bool> {
            if let Some(filter) = if grouped {
                having.as_ref().filter(|_| !post_group)
            } else {
                filter
                    .as_ref()
                    .filter(|_| physical.is_none() && table.is_none())
            } {
                if bind::evaluate(filter, row, parameters, context)? != Value::Bool(true) {
                    return Ok(true);
                }
            }
            let mut retain = |values: &mut Vec<Value>, value: Value| -> Result<()> {
                bytes = bytes
                    .checked_add(value.bytes())
                    .filter(|bytes| *bytes <= MAX_BYTES)
                    .ok_or_else(|| limit("query result memory limit exceeded"))?;
                values.push(value);
                Ok(())
            };
            let projection_context = context.with_row_number(results.len() as u64);
            let mut projected = Vec::with_capacity(projections.len());
            for (expression, deferred) in projections.iter().zip(&deferred) {
                let value = if *deferred {
                    Value::Null
                } else {
                    bind::evaluate(expression, row, parameters, projection_context)?
                };
                retain(&mut projected, value)?;
            }
            if let Some(seen) = &mut groups {
                if !seen.insert(series_plan::hash_key(&projected)) {
                    return Ok(true);
                }
            }
            let mut keys = Vec::with_capacity(order.len());
            for (key, _) in order {
                retain(
                    &mut keys,
                    key.evaluate(row, &projected, parameters, context)?,
                )?;
            }
            if let Some(slot) = window.as_ref().and_then(|plan| plan.hidden_key()) {
                retain(&mut keys, row[slot].clone())?;
            }
            let source = if has_deferred {
                let mut source = Vec::with_capacity(row.len());
                for value in row {
                    retain(&mut source, value.clone())?;
                }
                Some(source)
            } else {
                None
            };
            results.push((projected, keys, source));
            if unique.as_ref().is_some_and(|p| p.stop_after_first()) {
                return Ok(false);
            }
            if !distinct
                && window.is_none()
                && order.is_empty()
                && count.is_some_and(|count| results.len() as u64 >= offset.saturating_add(count))
            {
                return Ok(false);
            }
            Ok(true)
        };
        let ordered_sum = ordered_sum::Plan::build(self, context.scans);
        if count != Some(0) {
            if having.is_some() && group_by.is_empty() && aggregates.is_empty() {
                // A single implicit group without aggregates needs no input rows.
                visit(&[])?;
            } else if let Some(plan) = &routine {
                results = plan.scan(parameters, context)?;
            } else if let Some(plan) = &parallel {
                plan.scan(context, &mut visit)?;
            } else if let Some(plan) = &unique {
                plan.scan(parameters, context, &mut visit)?;
            } else if let Some(plan) = &physical {
                plan.scan(parameters, context, &mut visit)?;
            } else if let Some(plan) = &table {
                plan.scan(parameters, context, &mut visit)?;
            } else if let Some(scan) = &ordered_sum {
                scan.execute(self, parameters, context, &mut visit)?;
            } else if !grouped {
                view_execution::scan(plans, filter.as_ref(), parameters, context, &mut visit)?;
            } else {
                grouping::scan(self, parameters, context, &mut visit)?;
            }
        }
        if let Some(window) = window {
            window.apply(&mut results, order)?;
        }
        if let Some(plan) = &unique {
            plan.finish(&mut results);
        } else if table.as_ref().is_some_and(|p| p.ordered_unique()) {
            results.dedup_by(|(a, _, _), (b, _, _)| a == b);
        } else if routine.is_none()
            && parallel.is_none()
            && *distinct
            && (physical.is_none() || (groups.is_none() && order.is_empty()))
        {
            // All values in a column have one bound type. NULLs compare equal here,
            // unlike SQL predicate equality. Sort in place to avoid a second row set.
            results.sort_unstable_by(|(a, _, _), (b, _, _)| a.cmp(b));
            results.dedup_by(|(a, _, _), (b, _, _)| a == b);
        }
        if ordered_sum.is_none()
            && unique.is_none()
            && !table.as_ref().is_some_and(|plan| plan.ordered())
        {
            let compare = |(_, a, _): &materialized_select::Row,
                           (_, b, _): &materialized_select::Row| {
                for ((a, b), (_, descending)) in a.iter().zip(b).zip(order) {
                    let ordering = super::order::compare(a, b);
                    let ordering = if *descending {
                        ordering.reverse()
                    } else {
                        ordering
                    };
                    if !ordering.is_eq() {
                        return ordering;
                    }
                }
                std::cmp::Ordering::Equal
            };
            if *cube && !order.is_empty() {
                super::order::partition_sort(&mut results, compare);
            } else {
                super::order::sort(&mut results, order, projections, compare);
            }
        }
        if *distinct && physical.is_some() && groups.is_none() && !order.is_empty() {
            // The plan requires the sort keys to cover all distinct columns.
            results.dedup_by(|(a, _, _), (b, _, _)| a == b);
        }
        // Clamp before converting to usize or adding: SQL int8 counts can exceed row counts.
        let start = offset.min(results.len() as u64) as usize;
        let length = count
            .unwrap_or(u64::MAX)
            .min((results.len() - start) as u64) as usize;
        let end = page_end(
            &results,
            start,
            length,
            *with_ties,
            |(_, a, _), (_, b, _)| {
                a.iter()
                    .zip(b)
                    .take(order.len())
                    .all(|(left, right)| super::order::compare(left, right).is_eq())
            },
        );
        Ok(materialized_select::Rows {
            relations,
            projections,
            parameters,
            context: caller_context,
            deferred,
            input: results.into_iter(),
            position: 0,
            start,
            end,
            bytes,
            failure: None,
        })
    }
}

impl Catalog {
    pub(super) fn set_objects(&mut self, objects: super::large_object::Registry) {
        self.objects = objects;
        self.column_catalogs = Default::default();
    }
}
impl currtid::Resolver<'_> {
    pub(super) fn object_description(self, id: u32) -> Option<String> {
        self.0.objects.description(id)
    }
}
