use super::*;

pub(super) const FIRST_USER_OID: u64 = 16_384;
const EXHAUSTED: u64 = u32::MAX as u64 + 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in super::super) enum RelationKind {
    Table,
    Foreign,
    Sequence,
    View,
    Index,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in super::super) struct RelationIdentity {
    pub oid: u32,
    pub kind: RelationKind,
}

pub(super) fn entry_bytes(name: &str) -> usize {
    std::mem::size_of::<(String, u32)>() + name.len() + 128
}

impl Catalog {
    // Called on the administration command's staged catalog. Views,
    // constraints, ACLs, comments and regclass values follow the original
    // OID. Parent links, sequence owners and column qualifiers store names.
    pub(super) fn rename_table(&mut self, old: &str, new: String, actor: u32) -> Result<()> {
        self.check_relation_owner(actor, old, "table")?;
        if !self
            .namespaces
            .acls
            .schema_create(actor, "public", &self.namespaces)
        {
            return Err(SqlError::new(
                "42501",
                "permission denied for schema public",
            ));
        }
        require_writable(&RelationName::new(None, new.clone()))?;
        if self.relation_oids.contains_key(&new) {
            return Err(SqlError::new(
                "42P07",
                format!("relation \"{new}\" already exists"),
            ));
        }
        let types = self.enum_types();
        if types.vector.owns_name(&new)
            || (new == "hstore" && types.hstore.is_some())
            || types.resolve(Some("public"), &new).is_some()
        {
            return Err(SqlError::new(
                "42710",
                format!("type \"{new}\" already exists"),
            ));
        }
        if self.materialized(old)
            || self.partitioned(old)
            || types.base.tables.contains_key(old)
            || types.base.row_types.contains_key(old)
            || self
                .tables
                .get(old)
                .is_none_or(|table| table.parents.iter().any(|p| self.partitioned(p)))
        {
            return Err(SqlError::new("0A000", "renaming requires an ordinary heap"));
        }
        let mut table = self.tables.remove(old).unwrap();
        for column in &mut table.columns {
            column.qualifier = Some(new.clone());
        }
        for child in self.tables.values_mut() {
            for rule in &mut child.rules {
                if let [rules::Action::Insert(action)] = rule.actions.as_mut_slice() {
                    if action.target.name == old {
                        action.target.name.clone_from(&new);
                    }
                }
            }
            for parent in &mut child.parents {
                if parent == old {
                    parent.clone_from(&new);
                }
            }
        }
        for owner in self.sequence_owners.values_mut() {
            if owner.table == old {
                owner.table.clone_from(&new);
            }
        }
        let oid = self.relation_oids.remove(old).unwrap();
        self.relation_oids.insert(new.clone(), oid);
        self.tables.insert(new, table);
        Ok(())
    }

    pub(super) fn sizes(&self) -> crate::sql::regclass::StorageMap {
        use crate::sql::regclass::Storage;
        if let Some(sizes) = &self.column_catalogs.snapshot_sizes {
            return sizes.clone();
        }
        let mut sizes = BTreeMap::new();
        for (name, table) in &self.tables {
            if let Some(&oid) = self.relation_oids.get(name) {
                let size = table.heap.as_ref().map_or_else(
                    || table.rows.dense_allocation(table),
                    |heap| heap.allocated(),
                );
                let node = if self.partitioned(name) { 0 } else { oid };
                sizes.insert(
                    oid,
                    Storage {
                        bytes: Some(size),
                        node,
                        space: table.tablespace.unwrap_or(0),
                    },
                );
            }
            if let Some(oid) = table.options.as_ref().and_then(|o| o.toast_oid) {
                let size = if table.tracks_storage() || table.heap.is_some() {
                    table.layout().overflow_bytes()
                } else {
                    0
                };
                sizes.insert(
                    oid,
                    Storage {
                        bytes: Some(size),
                        node: oid,
                        space: 0,
                    },
                );
                if let Some(index) = table.options.as_ref().and_then(|opts| opts.toast_index) {
                    let node = table
                        .options
                        .as_ref()
                        .and_then(|opts| opts.toast_node)
                        .unwrap_or(index);
                    sizes.insert(
                        index,
                        Storage {
                            bytes: None,
                            node,
                            space: 0,
                        },
                    );
                }
            }
            if self.partitioned(name) {
                continue;
            }
            for index in table.index_names() {
                if let Some(&oid) = self.relation_oids.get(index) {
                    let node = self.index_nodes.get(&oid).copied().unwrap_or(oid);
                    sizes.insert(
                        oid,
                        Storage {
                            bytes: None,
                            node,
                            space: 0,
                        },
                    );
                }
            }
            for index in &table.ordered_indexes {
                if let Some(storage) = self
                    .relation_oids
                    .get(index.name.as_ref())
                    .and_then(|oid| sizes.get_mut(oid))
                {
                    storage.bytes = Some(index.allocation());
                }
            }
        }
        for name in self.sequences.keys() {
            if let Some(&oid) = self.relation_oids.get(name) {
                sizes.insert(
                    oid,
                    Storage {
                        bytes: None,
                        node: oid,
                        space: 0,
                    },
                );
            }
        }
        std::sync::Arc::new(sizes)
    }

    fn publishable(&self) -> std::sync::Arc<BTreeSet<u32>> {
        let permanent = self
            .tables
            .keys()
            .filter_map(|name| self.relation_oids.get(name))
            .copied()
            .filter(|oid| {
                !self
                    .temporary
                    .as_ref()
                    .is_some_and(|state| state.names.values().any(|id| id == oid))
            });
        std::sync::Arc::new(permanent.collect())
    }

    pub(in super::super) fn relation_names(&self) -> super::super::regclass::RelationNames {
        let schema_grants = self.namespaces.grants();
        super::super::regclass::RelationNames {
            access_methods: std::sync::Arc::new(
                self.methods
                    .iter()
                    .map(|(name, method)| (method.oid, name.clone()))
                    .collect(),
            ),
            table_columns: std::sync::Arc::new(
                self.tables
                    .iter()
                    .filter_map(|(name, t)| {
                        let oid = *self.relation_oids.get(name)?;
                        let columns = t
                            .columns
                            .iter()
                            .enumerate()
                            .map(|(i, c)| (t.physical_slot(i) + 1, c.name.clone()))
                            .collect();
                        Some((oid, columns))
                    })
                    .collect(),
            ),
            constraint_owners: std::sync::Arc::new(
                self.tables
                    .iter()
                    .flat_map(|(name, t)| {
                        t.constraint_oids.iter().filter_map(move |(key, identity)| {
                            Some((identity.oid, (key.clone(), *self.relation_oids.get(name)?)))
                        })
                    })
                    .collect(),
            ),
            materialized_views: std::sync::Arc::new(
                self.materializations
                    .keys()
                    .filter_map(|n| self.relation_oids.get(n).copied())
                    .collect(),
            ),
            statistics_columns: self.stats_columns(),
            sizes: self.sizes(),
            publishable: self.publishable(),
            indexes: self.index_definitions(),
            temporary_indexes: self.column_catalogs.temporary_indexes.clone(),
            temporary: self
                .temporary
                .as_ref()
                .map(|state| state.names.clone())
                .unwrap_or_default(),
            names: self.relation_oids.clone(),
            restricted: self.namespaces.acls.restricted(),
            role_comments: self.namespaces.acls.comments(),
            role_oids: self.namespaces.acls.role_oids(),
            output_path: None,
            schema_oids: schema_grants
                .keys()
                .filter_map(|n| self.namespaces.oid(n).map(|id| (n.clone(), id)))
                .collect(),
            type_schema_usage: self.type_schema_usage(),
            schema_grants,
            comments: self.relation_comments.clone(),
            enums: self.enum_types().clone(),
            partition_constraints: self.partition_constraints().into(),
            partition_keys: self
                .range_keys
                .iter()
                .filter_map(|(name, keys)| {
                    let method = if self.partitions.roots.contains_key(name) {
                        "HASH"
                    } else if self.partitions.lists.contains(name) {
                        "LIST"
                    } else {
                        "RANGE"
                    };
                    let keys = self.partition_key_sql(name, keys, true);
                    Some((*self.relation_oids.get(name)?, format!("{method} ({keys})")))
                })
                .collect(),
            partition_roots: self.partition_roots(),
            hash_class_validity: self.hash_class_validity(),
            hash_keys: self.hash_keys(),
            routines: self.routines.clone(),
        }
    }

    pub(in super::super) fn sequence_id_for_oid(&self, oid: u32) -> Result<u64> {
        if let Some(name) = super::super::regclass::catalog_name(oid) {
            return Err(SqlError::new(
                "42809",
                format!("cannot open relation \"{name}\""),
            ));
        }
        let name = self
            .relation_oids
            .iter()
            .find(|(_, value)| **value == oid)
            .map(|(name, _)| name)
            .ok_or_else(|| {
                SqlError::new("XX000", format!("could not open relation with OID {oid}"))
            })?;
        if !self.sequences.contains_key(name) {
            return Err(SqlError::new(
                "42809",
                format!("cannot open relation \"{name}\""),
            ));
        }
        self.sequence_id(&RelationName::new(Some("public".into()), name.clone()))
    }

    pub(super) fn relation_oid_bytes(&self) -> usize {
        self.relation_oids
            .keys()
            .map(|name| entry_bytes(name))
            .sum::<usize>()
            + (self.relation_estimates.len() + self.index_nodes.len()) * 64
            + self
                .statistics
                .values()
                .map(multivariate::Entry::bytes)
                .sum::<usize>()
    }

    pub(in super::super) fn relation_identity(
        &self,
        name: &RelationName,
    ) -> Result<RelationIdentity> {
        if name.catalog_visible() {
            if let Some(oid) = super::super::regclass::catalog_oid(&name.name) {
                return Ok(RelationIdentity {
                    oid,
                    kind: if name.name == super::super::regclass::NUMA_VIEW
                        || super::server_views::NAMES.contains(&name.name.as_str())
                        || matches!(name.name.as_str(), "pg_stats" | "pg_roles")
                    {
                        RelationKind::View
                    } else if super::super::regclass::OID_INDEXES
                        .iter()
                        .any(|&(_, _, id)| id == oid)
                    {
                        RelationKind::Index
                    } else {
                        RelationKind::Table
                    },
                });
            }
        }
        if name.public_visible() {
            let kind = if self.tables.contains_key(&name.name) {
                Some(RelationKind::Table)
            } else if self.is_foreign_table(&name.name) {
                Some(RelationKind::Foreign)
            } else if self.sequences.contains_key(&name.name) {
                Some(RelationKind::Sequence)
            } else if self.views.contains_key(&name.name) {
                Some(RelationKind::View)
            } else if self
                .tables
                .values()
                .any(|table| table.index_names().any(|index| index == name.name))
            {
                Some(RelationKind::Index)
            } else {
                None
            };
            if let Some(kind) = kind {
                let oid =
                    self.relation_oids.get(&name.name).copied().ok_or_else(|| {
                        limit("stored relation identity missing; migration required")
                    })?;
                return Ok(RelationIdentity { oid, kind });
            }
        }
        Err(SqlError::new(
            "42P01",
            format!("relation \"{name}\" does not exist"),
        ))
    }

    pub(super) fn validate_relation_state(&self) -> Result<()> {
        let invalid = || limit("invalid stored relation identity state");
        if self.relation_format.is_none() {
            return if self.next_relation_oid.is_none()
                && self.relation_oids.is_empty()
                && self.foreign.tables.is_empty()
                && self
                    .tables
                    .values()
                    .all(|table| table.index_names().next().is_none())
            {
                Ok(())
            } else {
                Err(invalid())
            };
        }
        let next = self.next_relation_oid.ok_or_else(invalid)?;
        if self.relation_format != Some(1)
            || !(FIRST_USER_OID..=EXHAUSTED).contains(&next)
            || self.relation_oids.len()
                != self.tables.len()
                    + self.foreign.tables.len()
                    + self.sequences.len()
                    + self.views.len()
                    + self
                        .tables
                        .values()
                        .map(|table| table.index_names().count())
                        .sum::<usize>()
        {
            return Err(invalid());
        }
        let mut seen = BTreeSet::new();
        for (name, expected_kind) in self
            .tables
            .keys()
            .map(|name| (name.as_str(), RelationKind::Table))
            .chain(
                self.foreign
                    .tables
                    .keys()
                    .map(|name| (name.as_str(), RelationKind::Foreign)),
            )
            .chain(
                self.sequences
                    .keys()
                    .map(|name| (name.as_str(), RelationKind::Sequence)),
            )
            .chain(
                self.views
                    .keys()
                    .map(|name| (name.as_str(), RelationKind::View)),
            )
            .chain(
                self.tables
                    .values()
                    .flat_map(|table| table.index_names().map(|name| (name, RelationKind::Index))),
            )
        {
            let identity = self
                .relation_identity(&RelationName::new(Some("public".into()), name.to_owned()))
                .map_err(|_| invalid())?;
            if identity.kind != expected_kind
                || u64::from(identity.oid) < FIRST_USER_OID
                || u64::from(identity.oid) >= next
                || !seen.insert(identity.oid)
            {
                return Err(invalid());
            }
        }
        for opts in self.tables.values().filter_map(|t| t.options.as_ref()) {
            if [opts.toast_oid, opts.toast_index, opts.toast_node]
                .into_iter()
                .flatten()
                .any(|id| !(FIRST_USER_OID..next).contains(&u64::from(id)) || !seen.insert(id))
                || opts.toast_oid.is_none()
                    && (!opts.toast.is_empty() || opts.toast_index.is_some())
                || opts.toast_node.is_some() && opts.toast_index.is_none()
                || opts.main.len() + opts.toast.len() > 64
                || opts
                    .main
                    .iter()
                    .chain(&opts.toast)
                    .any(|s| s.len() > 1100 || s.contains('\0'))
            {
                return Err(limit("invalid stored relation options"));
            }
        }
        self.validate_constraint_oids(&mut seen, next)?;
        Ok(())
    }

    pub(in super::super) fn migrate_relations(&mut self) -> Result<bool> {
        self.validate()?;
        if self.relation_format.is_some() {
            return Ok(false);
        }
        let mut names: Vec<_> = self
            .tables
            .keys()
            .chain(self.sequences.keys())
            .cloned()
            .collect();
        names.sort();
        let additional: usize = names.iter().map(|name| entry_bytes(name)).sum();
        let bytes = self.metadata_bytes()
            + self.ownership_bytes()
            + self
                .sequences
                .iter()
                .map(|(name, definition)| definition.bytes(name))
                .sum::<usize>()
            + self
                .tables
                .values()
                .map(|table| {
                    table
                        .defaults
                        .values()
                        .map(defaults::StoredDefault::bytes)
                        .sum::<usize>()
                        + table.rows.iter().flatten().map(Value::bytes).sum::<usize>()
                })
                .sum::<usize>();
        if bytes
            .checked_add(additional)
            .is_none_or(|bytes| bytes > MAX_CATALOG_BYTES)
        {
            return Err(limit(
                "stored catalog exceeds memory budget after relation identity migration",
            ));
        }
        self.relation_format = Some(1);
        self.next_relation_oid = Some(FIRST_USER_OID);
        for name in names {
            let oid = self.reserve_relation_oid()?;
            self.relation_oids.insert(name, oid);
        }
        self.validate()?;
        Ok(true)
    }

    pub(super) fn check_relation_oid_capacity(&self) -> Result<()> {
        match (self.relation_format, self.next_relation_oid) {
            (Some(1), Some(next)) if (FIRST_USER_OID..EXHAUSTED).contains(&next) => Ok(()),
            (Some(1), Some(EXHAUSTED)) => Err(limit("relation OID space exhausted")),
            _ => Err(limit("relation catalog requires migration")),
        }
    }

    pub(in super::super) fn reserve_relation_oid(&mut self) -> Result<u32> {
        self.check_relation_oid_capacity()?;
        let oid = self.next_relation_oid.expect("validated allocator");
        self.next_relation_oid = Some(oid + 1);
        Ok(oid as u32)
    }

    pub(super) fn validate_index_nodes(&self) -> Result<()> {
        if self.index_nodes.is_empty() {
            return Ok(());
        }
        let physical: BTreeSet<_> = self
            .tables
            .iter()
            .filter(|(name, _)| !self.partitioned(name))
            .flat_map(|(_, t)| t.index_names())
            .filter_map(|n| self.relation_oids.get(n).copied())
            .collect();
        let occupied: BTreeSet<_> = self.relation_oids.values().copied().collect();
        let mut seen = BTreeSet::new();
        for (&id, &node) in &self.index_nodes {
            if !physical.contains(&id)
                || !seen.insert(node)
                || occupied.contains(&node)
                || !(FIRST_USER_OID..self.next_relation_oid.unwrap_or_default())
                    .contains(&u64::from(node))
            {
                return Err(limit("invalid index storage identity"));
            }
        }
        Ok(())
    }
    pub(super) fn rewrite_index_node(&mut self, index: &str) -> Result<()> {
        let id = self
            .relation_oids
            .get(index)
            .copied()
            .ok_or_else(|| limit("missing index identity"))?;
        let node = self.reserve_relation_oid()?;
        self.index_nodes.insert(id, node);
        self.class_catalog.take();
        Ok(())
    }
    pub(super) fn replace_index_identity(&mut self, index: &str) -> Result<()> {
        let old = self.relation_oids[index];
        let new = self.reserve_relation_oid()?;
        self.relation_estimates.remove(&old);
        self.index_nodes.remove(&old);
        self.remap_relation_oid(index, new)?;
        for foreign in self
            .tables
            .values_mut()
            .flat_map(|table| &mut table.foreign_keys)
        {
            if foreign.key == old {
                foreign.key = new;
            }
        }
        if let Some(comments) = self.relation_comments.remove(&old) {
            self.relation_comments.insert(new, comments);
            self.description_catalog.take();
        }
        Ok(())
    }
    pub(in super::super) fn remap_relation_oid(&mut self, name: &str, oid: u32) -> Result<()> {
        if !self.relation_oids.contains_key(name)
            || u64::from(oid) < FIRST_USER_OID
            || self
                .relation_oids
                .iter()
                .any(|(other, value)| other != name && *value == oid)
        {
            return Err(limit("invalid relation identity remap"));
        }
        self.class_catalog.take();
        self.column_catalogs = Default::default();
        if let Some(old) = self.relation_oids.insert(name.into(), oid) {
            if let Some(stats) = self.relation_estimates.remove(&old) {
                self.relation_estimates.insert(oid, stats);
            }
        }
        self.next_relation_oid = Some(
            self.next_relation_oid
                .unwrap_or(FIRST_USER_OID)
                .max(u64::from(oid) + 1),
        );
        Ok(())
    }

    pub(in super::super) fn merge_relation_allocator(&mut self, committed: &Catalog) {
        self.next_relation_oid = Some(
            self.next_relation_oid
                .unwrap_or(FIRST_USER_OID)
                .max(committed.next_relation_oid.unwrap_or(FIRST_USER_OID)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{parser, run};

    #[test]
    fn actual_relations_have_distinct_stable_kind_aware_oids() {
        let mut catalog = Catalog::default();
        for sql in ["CREATE TABLE entries (id int)", "CREATE SEQUENCE ids"] {
            run(sql, &mut catalog).unwrap();
        }
        let table = catalog
            .relation_identity(&RelationName::new(None, "entries".into()))
            .unwrap();
        let sequence = catalog
            .relation_identity(&RelationName::new(Some("public".into()), "ids".into()))
            .unwrap();
        assert_eq!(table.kind, RelationKind::Table);
        assert_eq!(sequence.kind, RelationKind::Sequence);
        assert_ne!(table.oid, sequence.oid);
        assert_ne!(u64::from(sequence.oid), catalog.sequence_ids["ids"]);
        for (name, oid) in [
            ("pg_type", 1247),
            ("pg_range", 3541),
            ("pg_class", 1259),
            ("pg_attribute", 1249),
            ("pg_attrdef", 2604),
            ("pg_collation", 3456),
        ] {
            assert_eq!(
                catalog
                    .relation_identity(&RelationName::new(Some("pg_catalog".into()), name.into()))
                    .unwrap()
                    .oid,
                oid
            );
            assert!(
                catalog
                    .relation_identity(&RelationName::new(Some("public".into()), name.into()))
                    .is_err()
            );
        }
        assert!(
            catalog
                .relation_identity(&RelationName::new(None, "missing_relation".into()))
                .is_err()
        );
        run("DROP TABLE entries", &mut catalog).unwrap();
        run("CREATE TABLE entries (id int)", &mut catalog).unwrap();
        assert_ne!(catalog.relation_oids["entries"], table.oid);
        catalog.validate().unwrap();
    }

    #[test]
    fn allocator_exhausts_without_wrap_or_partial_relation() {
        let mut catalog = Catalog {
            next_relation_oid: Some(u64::from(u32::MAX)),
            ..Catalog::default()
        };
        run("CREATE TABLE final_oid (id int)", &mut catalog).unwrap();
        assert_eq!(catalog.relation_oids["final_oid"], u32::MAX);
        assert_eq!(catalog.next_relation_oid, Some(EXHAUSTED));
        let before = serde_json::to_value(&catalog).unwrap();
        for sql in [
            "CREATE TABLE exhausted (id int)",
            "CREATE SEQUENCE exhausted",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "54000");
            assert_eq!(serde_json::to_value(&catalog).unwrap(), before);
        }
        catalog.validate().unwrap();
    }

    #[test]
    fn registry_corruption_is_rejected_and_legacy_migrates_once() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE entries (id int)", &mut catalog).unwrap();
        run("CREATE SEQUENCE ids", &mut catalog).unwrap();
        let original = serde_json::to_value(&catalog).unwrap();
        for field in ["relation_format", "next_relation_oid", "relation_oids"] {
            let mut damaged = original.clone();
            damaged.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<Catalog>(damaged).is_err());
        }
        for (field, value) in [
            ("relation_format", serde_json::json!(2)),
            ("next_relation_oid", serde_json::json!(16384)),
            ("next_relation_oid", serde_json::json!(4294967297_u64)),
            (
                "relation_oids",
                serde_json::json!({"entries":16384,"ids":16384}),
            ),
            (
                "relation_oids",
                serde_json::json!({"entries":1247,"ids":16385}),
            ),
            (
                "relation_oids",
                serde_json::json!({"wrong":16384,"ids":16385}),
            ),
            ("relation_oids", serde_json::json!({"entries":16384})),
        ] {
            let mut damaged = original.clone();
            damaged[field] = value;
            assert!(
                serde_json::from_value::<Catalog>(damaged)
                    .unwrap()
                    .validate()
                    .is_err(),
                "{field}"
            );
        }
        let mut legacy = original;
        for field in ["relation_format", "next_relation_oid", "relation_oids"] {
            legacy.as_object_mut().unwrap().remove(field);
        }
        let mut legacy: Catalog = serde_json::from_value(legacy).unwrap();
        legacy.validate().unwrap();
        assert!(legacy.migrate_relations().unwrap());
        assert!(!legacy.migrate_relations().unwrap());
        legacy.validate().unwrap();
    }

    #[test]
    fn snapshots_project_identity_registry_and_charge_before_cloning() {
        let mut catalog = Catalog::default();
        for sql in [
            "CREATE SEQUENCE ids",
            "CREATE TABLE entries (id int DEFAULT nextval('ids'))",
            "CREATE TABLE unrelated (id int)",
        ] {
            run(sql, &mut catalog).unwrap();
        }
        let Statement::Select(select) = parser::parse("SELECT * FROM entries").unwrap() else {
            panic!()
        };
        let snapshot = catalog.snapshot_for_select(&select, MAX_BYTES).unwrap();
        snapshot.catalog().validate().unwrap();
        assert_eq!(snapshot.catalog().relation_oids.len(), 2);
        assert_eq!(
            snapshot.catalog().relation_oids["entries"],
            catalog.relation_oids["entries"]
        );
        assert_eq!(
            snapshot.catalog().relation_oids["ids"],
            catalog.relation_oids["ids"]
        );
        assert!(
            catalog
                .snapshot_for_select(&select, snapshot.payload_bytes() - 1)
                .is_err()
        );
    }
}

#[test]
fn replacing_an_index_transfers_its_description() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE metrics(i int)", &mut catalog).unwrap();
    run("CREATE INDEX idx ON metrics USING brin (i)", &mut catalog).unwrap();
    let old = catalog.relation_oids["idx"];
    catalog
        .relation_comments
        .entry(old)
        .or_default()
        .insert(0, "metrics range".into());
    catalog.replace_index_identity("idx").unwrap();
    let new = catalog.relation_oids["idx"];
    assert_ne!(old, new);
    assert!(!catalog.relation_comments.contains_key(&old));
    assert_eq!(catalog.relation_comments[&new][&0], "metrics range");
}
