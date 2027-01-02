use super::*;

pub(super) fn rename_label(value: &mut Value, oid: u32, old: &str, new: &str) {
    match value {
        Value::Enum(v) if v.oid == oid && v.label == old => v.label = new.to_owned(),
        Value::Array(a) if matches!(a.element,crate::sql::array::Element::Enum(id,_) if id==oid) => {
            for v in &mut a.values {
                rename_label(v, oid, old, new)
            }
        }
        _ => {}
    }
}

impl Catalog {
    pub(super) fn change_enum(
        &mut self,
        name: RelationName,
        change: crate::sql::parser::EnumChange,
        path: crate::sql::SearchPath,
    ) -> Result<()> {
        use crate::sql::{array::Element, parser::EnumChange};
        name.require_public_write()?;
        let oid = self
            .enum_types()
            .resolve(name.schema.as_deref(), &name.name)
            .filter(|_| path.public_visible(name.schema.as_deref()))
            .ok_or_else(|| SqlError::new("42704", format!("type \"{name}\" does not exist")))?;
        if self.enum_types().definition(oid).is_none()
            && !(matches!(change, EnumChange::Drop)
                && self.enum_types().definitions[&oid].range.is_some())
        {
            return Err(SqlError::new("42809", format!("\"{name}\" is not an enum")));
        }
        self.range_catalog.take();
        self.enum_type_catalog.take();
        self.enum_label_catalog.take();
        self.column_catalogs = Default::default();
        let registry = self.enums.as_mut().unwrap();
        let uses_type = |ty| {
            matches!(ty,Type::Range(crate::sql::ranges::Kind::User(id,_)) if id==oid)
                || matches!(ty,Type::MultiRange(kind) | Type::Array(Element::UserMultiRange(kind,_)) if kind.range().oid() as u32 == oid)
                || matches!(ty,Type::Enum(id)|Type::Array(Element::Enum(id,_)) if id==oid)
        };
        match change {
            EnumChange::Drop => {
                let dependent = || {
                    SqlError::new(
                        "2BP01",
                        format!("cannot drop type {name} because other objects depend on it"),
                    )
                    .hint("Use DROP ... CASCADE to drop the dependent objects too.")
                };
                for (table, t) in &self.tables {
                    if let Some(col) = t.columns.iter().find(|c| uses_type(c.ty)) {
                        return Err(dependent().detail(format!(
                            "column {} of table {table} depends on type {name}",
                            col.name
                        )));
                    }
                }
                self.namespaces.acls.remove_rights(oid);
                registry.definitions.remove(&oid);
                return self.validate().map_err(|_| dependent());
            }
            EnumChange::Rename(new) => {
                if self.tables.contains_key(&new)
                    || self.views.contains_key(&new)
                    || registry.resolve(Some("public"), &new).is_some()
                    || registry.multirange_named(&new).is_some()
                {
                    return Err(SqlError::new(
                        "42710",
                        format!("type \"{new}\" already exists"),
                    ));
                }
                registry.definitions.get_mut(&oid).unwrap().name = new;
            }
            EnumChange::RenameValue(old, new) => {
                if new.len() > 63 {
                    return Err(
                        SqlError::new("42602", format!("invalid enum label \"{new}\""))
                            .detail("Labels must be 63 bytes or less."),
                    );
                }
                let labels = &mut registry.definitions.get_mut(&oid).unwrap().labels;
                let i = labels
                    .iter()
                    .position(|label| *label == old)
                    .ok_or_else(|| {
                        SqlError::new("22023", format!("\"{old}\" is not an existing enum label"))
                    })?;
                if labels.contains(&new) {
                    return Err(SqlError::new(
                        "42710",
                        format!("enum label \"{new}\" already exists"),
                    ));
                }
                labels[i] = new.clone();
                // Stored enum values include the display label alongside their stable ordering key.
                for table in self.tables.values_mut() {
                    for default in table.defaults.values_mut() {
                        default.rename_enum_value(oid, &old, &new)
                    }
                    if !table.columns.iter().any(|col| uses_type(col.ty)) {
                        continue;
                    }
                    let mut rows = table.rows.to_vec();
                    for row in &mut rows {
                        for value in row {
                            rename_label(value, oid, &old, &new)
                        }
                    }
                    table.rows = rows.into();
                    table.rebuild_indexes()?;
                }
            }
        }
        self.validate()
    }
}

impl Catalog {
    pub(super) fn create_domain(
        &mut self,
        base: Type,
        name: RelationName,
        path: crate::sql::SearchPath,
        labels: Vec<String>,
        checks: crate::sql::domains::Checks,
    ) -> Result<()> {
        let schema = name.schema.as_deref().filter(|s| *s != "public");
        if matches!(
            schema,
            Some("pg_catalog" | "pg_temp" | "information_schema")
        ) {
            return Err(SqlError::new("0A000", "unsupported domain namespace"));
        }
        if schema.is_none() && !path.public_visible(name.schema.as_deref()) {
            return Err(SqlError::new(
                "3F000",
                "no schema has been selected to create in",
            ));
        }
        if matches!(base, Type::Base(_))
            && !matches!(
                self.enum_types().base.layout(base)?,
                crate::sql::base::Layout::Text | crate::sql::base::Layout::Varchar
            )
        {
            return Err(SqlError::new("0A000", "unsupported domain base type"));
        }
        let domain = if let Type::Enum(id) = base {
            let registry = self.enum_types();
            let definition = registry
                .definition(id)
                .ok_or_else(|| SqlError::new("42704", "missing enum"))?;
            let mut allowed = BTreeSet::new();
            for label in labels {
                crate::sql::enums::input_with_path(&label, id, registry, path)?;
                let i = definition.labels.iter().position(|s| *s == label).unwrap();
                allowed.insert(
                    *definition
                        .label_oids
                        .get(i)
                        .ok_or_else(|| SqlError::new("0A000", "missing label identity"))?,
                );
            }
            Some((id, allowed))
        } else {
            None
        };
        let key = self.schema_relation(schema.unwrap_or("public"), &name.name)?;
        if self.tables.contains_key(&key) || self.views.contains_key(&key) {
            return Err(SqlError::new(
                "42710",
                format!(r#"type "{}" already exists"#, name.name),
            ));
        }
        let uuid_check = if let Some(function) = checks.function {
            let schema = self.function_schema(&function, path)?;
            let oid = self
                .routines
                .resolve_signature(&schema, &function.name, &[Type::Uuid])
                .ok_or_else(|| {
                    SqlError::new("42883", format!("function {function}(uuid) does not exist"))
                })?;
            self.routines.validate_uuid_check(oid)?;
            Some(oid)
        } else {
            None
        };
        if let Some(default) = &checks.row_default {
            let Type::Composite(id) = base else {
                return Err(limit("invalid domain default"));
            };
            default.evaluate(id, self.enum_types())?;
        }
        // The domain owns the immediately following OID for its array type.
        let oid = self.reserve_relation_oid()?;
        self.reserve_relation_oid()?;
        let registry = self.enums.get_or_insert_with(Default::default);
        registry.insert_type(oid, name.name, vec![], None, schema.map(str::to_owned))?;
        let d = registry.definitions.get_mut(&oid).expect("inserted domain");
        d.assign_ids(oid)?;
        d.enum_domain = domain;
        d.text_domain = base == Type::Text;
        d.range_check = checks.range;
        d.domain_not_null = checks.not_null;
        d.row_default = checks.row_default;
        d.container_checks = checks.container;
        d.uuid_check = uuid_check;
        d.scalar_domain = matches!(
            base,
            Type::Composite(_)
                | Type::Base(_)
                | Type::Bool
                | Type::Date
                | Type::Int4
                | Type::Int4Range
                | Type::Int4MultiRange
                | Type::TsVector
                | Type::Uuid
        )
        .then_some(base);
        d.varchar_domain = base == Type::Varchar(None);
        d.int_array_domain = base == Type::Array(crate::sql::array::Element::Int4);
        if self
            .metadata_bytes()
            .saturating_add(self.enum_types().bytes() * 2)
            > MAX_BYTES
        {
            return Err(limit("enum catalog exceeds memory budget"));
        }
        Ok(())
    }

    pub(super) fn drop_domain(
        &mut self,
        name: RelationName,
        path: crate::sql::SearchPath,
        cascade: bool,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<()> {
        let oid = self
            .enum_types()
            .resolve(name.schema.as_deref(), &name.name)
            .filter(|_| name.schema.is_some() || path.public_visible(None))
            .ok_or_else(|| SqlError::new("42704", format!("type \"{name}\" does not exist")))?;
        if self.enum_types().domain(oid).is_none() {
            return Err(SqlError::new(
                "42809",
                format!("\"{name}\" is not a domain"),
            ));
        }
        let message = || {
            SqlError::new(
                "2BP01",
                format!("cannot drop type {name} because other objects depend on it"),
            )
            .hint("Use DROP ... CASCADE to drop the dependent objects too.")
        };
        let ranges: Vec<_> = self
            .enum_types()
            .definitions
            .values()
            .filter(|d| d.range == Some(crate::sql::ranges::Definition::Int4Domain(oid)))
            .map(|d| d.name.clone())
            .collect();
        let mut dropped = Vec::new();
        for range in ranges {
            if !cascade {
                return Err(message().detail(format!("type {range} depends on type {name}")));
            }
            self.change_enum(
                RelationName {
                    schema: Some("public".into()),
                    name: range.clone(),
                    position: None,
                },
                crate::sql::parser::EnumChange::Drop,
                path,
            )?;
            dropped.push(format!("drop cascades to type {range}"));
        }
        self.enums.as_mut().unwrap().definitions.remove(&oid);
        self.enum_type_catalog.take();
        // Work on the caller's staged catalog. Other dependencies are checked
        // by validation before any cascade notice is emitted.
        let mut dependent = self
            .tables
            .iter()
            .filter_map(|(key, table)| {
                let first = table
                    .columns
                    .iter()
                    .position(|col| !self.enum_types().valid_domain(col.ty))?;
                Some((self.relation_oids.get(key).copied(), key.clone(), first))
            })
            .collect::<Vec<_>>();
        dependent.sort_unstable();
        for (_, key, first) in dependent {
            // DROP TABLE on a dependent partition root already removed its
            // descendants, which can also appear in this ordered worklist.
            let Some(table) = self.tables.get(&key) else {
                continue;
            };
            let relation = match scoped::unpack(&key) {
                Some((ns, raw)) => {
                    format!("{}.{raw}", self.namespaces.by_oid(ns).ok_or_else(message)?)
                }
                None => key.clone(),
            };
            if let Some(keys) = self.range_keys.get(&key)
                && table.columns[first..]
                    .iter()
                    .any(|col| keys.contains(&col.name) && !self.enum_types().valid_domain(col.ty))
            {
                if !cascade {
                    return Err(
                        message().detail(format!("table {relation} depends on type {name}"))
                    );
                }
                if scoped::unpack(&key).is_some() {
                    return Err(SqlError::new(
                        "0A000",
                        "schema-qualified partition domain cascade is unsupported",
                    ));
                }
                drop_tables::execute(
                    self,
                    &[RelationName::new(Some("public".into()), key.clone())],
                    crate::sql::SearchPath::Public,
                )?;
                dropped.push(format!("drop cascades to table {relation}"));
                continue;
            }
            if !cascade {
                return Err(message().detail(format!(
                    "column {} of table {relation} depends on type {name}",
                    table.columns[first].name
                )));
            }
            // Keep every surviving attribute number stable. A middle column
            // needs a physical dropped slot, and a populated table needs
            // tuple layout support for the previous descriptor.
            if table.columns[first..]
                .iter()
                .any(|c| self.enum_types().valid_domain(c.ty))
                || !table.rows.is_empty()
                || table.heap.is_some()
                || !table.parents.is_empty()
                || self.has_children(&key)
                || self.partitioned(&key)
                || table.index_names().next().is_some()
                || !table.foreign_keys.is_empty()
                || !table.checks.is_empty()
                || !table.rules.is_empty()
                || !table.triggers.is_empty()
                || table.not_null.iter().any(|&i| i >= first)
                || table.defaults.keys().any(|&i| i >= first)
            {
                return Err(SqlError::new(
                    "0A000",
                    "domain cascade requires trailing columns on empty unconstrained tables",
                ));
            }
            self.require_no_view_dependents(&key)?;
            let table = self.tables.get_mut(&key).unwrap();
            for col in table.columns.drain(first..) {
                dropped.push(format!(
                    "drop cascades to column {} of table {relation}",
                    col.name
                ));
            }
            table.attribute_stats.retain(|s| s.column < first);
            if let Some((_, counts)) = &mut table.null_counts {
                counts.truncate(first);
            }
        }
        self.column_catalogs = Default::default();
        self.class_catalog.take();
        self.validate().map_err(|_| message())?;
        if !dropped.is_empty() {
            let detail = dropped.join("\n");
            notices.push(if dropped.len() == 1 {
                SqlError::new("00000", detail)
            } else {
                SqlError::new(
                    "00000",
                    format!("drop cascades to {} other objects", dropped.len()),
                )
                .detail(detail)
            });
        }
        Ok(())
    }

    pub(super) fn add_enum_value(
        &mut self,
        change: super::super::parser::AddEnumValue,
        path: super::super::SearchPath,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<()> {
        let name = &change.name;
        name.require_public_write()?;
        let mut registry = self.enum_types().clone();
        let oid = registry
            .resolve(name.schema.as_deref(), &name.name)
            .filter(|_| path.public_visible(name.schema.as_deref()))
            .ok_or_else(|| SqlError::new("42704", format!("type \"{name}\" does not exist")))?;
        let def = registry
            .definitions
            .get_mut(&oid)
            .filter(|d| {
                !registry.base.types.contains_key(&oid)
                    && !registry.base.composites.contains_key(&oid)
                    && d.range.is_none()
                    && !d.text_domain
                    && !d.varchar_domain
                    && d.scalar_domain.is_none()
                    && !d.int_array_domain
                    && d.enum_domain.is_none()
            })
            .ok_or_else(|| SqlError::new("42809", format!("\"{name}\" is not an enum")))?;
        self.check_relation_oid_capacity()?;
        let id = self.next_relation_oid.expect("checked allocator") as u32;
        if !def.add_label(change, id, notices)? {
            return Ok(());
        }
        registry.validate()?;
        if self.metadata_bytes().saturating_add(registry.bytes() * 2) > MAX_BYTES {
            return Err(limit("enum catalog exceeds memory budget"));
        }
        self.reserve_relation_oid()?;
        self.enums = Some(registry);
        self.enum_label_catalog.take();
        Ok(())
    }

    pub(in super::super) fn mark_enum_additions(&mut self, oid: u32, committed: &Catalog) {
        if let (Some(old), Some(def)) = (
            committed.enum_types().definition(oid),
            self.enums
                .as_mut()
                .and_then(|r| r.definitions.get_mut(&oid)),
        ) {
            def.pending.extend(
                def.label_oids
                    .iter()
                    .filter(|id| !old.label_oids.contains(id))
                    .copied(),
            );
        }
    }

    pub(in super::super) fn commit_enum_additions(&mut self) {
        if let Some(registry) = self.enums.as_mut() {
            for def in registry.definitions.values_mut() {
                def.pending.clear();
            }
        }
    }

    pub(crate) fn enum_types(&self) -> &super::super::enums::Registry {
        self.enums
            .as_ref()
            .unwrap_or_else(|| super::super::enums::empty_registry())
    }
    pub(in super::super) fn enum_type_valid(&self, ty: Type) -> bool {
        if !self.enum_types().valid_domain(ty) {
            return false;
        }
        match ty {
            Type::Range(kind) => kind.registered(self.enum_types()),
            Type::MultiRange(kind) => kind.registered(self.enum_types()),
            Type::Array(super::super::array::Element::Range(super::super::ranges::Kind::User(
                ..,
            ))) => false,
            Type::Array(element @ super::super::array::Element::Enum(oid, _)) => {
                self.enum_types().array_element(oid) == Some(element)
            }
            Type::Enum(oid) => self.enum_types().definition(oid).is_some(),
            Type::Hstore(oid) => self.enum_types().hstore_oid() == Some(oid),
            Type::Halfvec(identity) => identity.registered(self.enum_types()),
            Type::Vector(identity) => identity.registered(self.enum_types()),
            _ => true,
        }
    }
    pub(super) fn validate_enum_state(&self) -> Result<()> {
        self.enum_types().validate()?;
        if let Some(g) = &self.enum_types().scalar_gin {
            if g.ids().any(|id| {
                u64::from(id) >= self.next_relation_oid.unwrap_or(0)
                    || self.relation_oids.values().any(|v| *v == id)
            }) {
                return Err(limit("invalid stored btree_gin identity"));
            }
        }
        if let Some(vector) = self.enum_types().vector.installation() {
            if vector.ids().into_iter().any(|oid| {
                u64::from(oid) >= self.next_relation_oid.unwrap_or(0)
                    || self.relation_oids.values().any(|value| *value == oid)
            }) || self.tables.contains_key("vector")
                || self.tables.contains_key("halfvec")
            {
                return Err(limit("invalid stored vector identity"));
            }
        }
        if let Some(unaccent) = &self.enum_types().unaccent {
            if unaccent.ids().any(|oid| {
                u64::from(oid) >= self.next_relation_oid.unwrap_or(0)
                    || self.relation_oids.values().any(|value| *value == oid)
            }) {
                return Err(limit("invalid stored unaccent identity"));
            }
        }
        if let Some(trigram) = &self.enum_types().pg_trgm {
            if trigram.ids().any(|oid| {
                u64::from(oid) >= self.next_relation_oid.unwrap_or(0)
                    || self.relation_oids.values().any(|value| *value == oid)
            }) {
                return Err(limit("invalid stored pg_trgm identity"));
            }
        }
        if let Some(hstore) = &self.enum_types().hstore {
            if hstore.ids().any(|oid| {
                u64::from(oid) >= self.next_relation_oid.unwrap_or(0)
                    || self.relation_oids.values().any(|value| *value == oid)
            }) || self.tables.contains_key("hstore")
            {
                return Err(limit("invalid stored hstore identity"));
            }
        }
        for (oid, definition) in &self.enum_types().definitions {
            if definition
                .array_oid
                .iter()
                .chain(&definition.multirange_oid)
                .chain(&definition.range_array_oid)
                .chain(&definition.label_oids)
                .chain(&definition.relation)
                .any(|id| {
                    u64::from(*id) >= self.next_relation_oid.unwrap_or(0)
                        || self.relation_oids.values().any(|v| v == id)
                })
            {
                return Err(limit("invalid stored enum auxiliary identity"));
            }
            if u64::from(*oid) >= self.next_relation_oid.unwrap_or(0)
                || self.relation_oids.values().any(|value| value == oid)
                || self.tables.contains_key(&self.schema_relation(
                    definition.composite_schema.as_deref().unwrap_or("public"),
                    &definition.name,
                )?)
                || (definition.multirange_oid.is_some()
                    && self.tables.contains_key(&self.schema_relation(
                        definition.companion_schema.as_deref().unwrap_or("public"),
                        &definition.companion_name(),
                    )?))
            {
                return Err(limit("invalid stored enum identity"));
            }
        }
        Ok(())
    }
    pub(super) fn create_owned_type(
        &mut self,
        name: RelationName,
        labels: Vec<String>,
        range: Option<(crate::sql::ranges::Definition, Option<RelationName>)>,
        actor: Option<u32>,
    ) -> Result<()> {
        let key = name.name.clone();
        self.create_user_type(name, labels, range)?;
        if let Some(owner) = actor {
            let oid = self
                .enum_types()
                .resolve(None, &key)
                .ok_or_else(|| limit("missing created type"))?;
            self.namespaces.acls.own(oid, owner);
        }
        Ok(())
    }
    pub(super) fn create_user_type(
        &mut self,
        name: RelationName,
        labels: Vec<String>,
        range: Option<(super::super::ranges::Definition, Option<RelationName>)>,
    ) -> Result<()> {
        name.require_public_write()?;
        let name = name.name;
        if self.tables.contains_key(&name) {
            return Err(SqlError::new(
                "42710",
                format!("type \"{name}\" already exists"),
            ));
        }
        self.check_relation_oid_capacity()?;
        let oid = self.next_relation_oid.expect("checked allocator") as u32;
        let mut registry = self.enum_types().clone();
        let count = match &range {
            None => 2 + labels.len(),
            Some((definition, supplied)) if definition.has_companion() => {
                let companion = super::super::enums::multirange_name(
                    &name,
                    supplied.as_ref().map(|n| n.name.as_str()),
                );
                let schema = supplied
                    .as_ref()
                    .and_then(|n| n.schema.as_deref())
                    .unwrap_or("public");
                let key = self.schema_relation(schema, &companion)?;
                if self.tables.contains_key(&key) || self.views.contains_key(&key) {
                    return Err(SqlError::new(
                        "42710",
                        format!("type \"{companion}\" already exists"),
                    ));
                }
                4
            }
            Some(_) => 2,
        };
        registry.insert_type(oid, name, labels, range, None)?;
        registry
            .definitions
            .get_mut(&oid)
            .expect("new type")
            .assign_ids(oid)?;
        registry.validate()?;
        let bytes = self.metadata_bytes().saturating_add(registry.bytes() * 2);
        if bytes > MAX_BYTES {
            return Err(limit("enum catalog exceeds memory budget"));
        }
        for _ in 0..count {
            self.reserve_relation_oid()?;
        }
        self.enums = Some(registry);
        self.enum_type_catalog.take();
        self.enum_label_catalog.take();
        self.range_catalog.take();
        Ok(())
    }
    pub(in super::super) fn remap_user_type_oid(&mut self, name: &str, oid: u32) -> Result<()> {
        let old = self
            .enum_types()
            .resolve(Some("public"), name)
            .ok_or_else(|| limit("missing created type"))?;
        if old != oid {
            if self.enum_types().definitions.contains_key(&oid)
                || self.relation_oids.values().any(|value| *value == oid)
            {
                return Err(limit("type identity collision"));
            }
            let registry = self.enums.as_mut().expect("created type registry");
            let mut definition = registry.definitions.remove(&old).expect("resolved type");
            definition.assign_ids(oid)?;
            registry.definitions.insert(oid, definition);
            self.namespaces.acls.move_owner(old, oid);
        }
        let def = &self.enum_types().definitions[&oid];
        let next = u64::from(oid)
            + 1
            + u64::from(def.array_oid.is_some())
            + u64::from(def.multirange_oid.is_some())
            + u64::from(def.range_array_oid.is_some())
            + def.label_oids.len() as u64;
        self.next_relation_oid = Some(self.next_relation_oid.unwrap_or(0).max(next));
        self.enum_type_catalog.take();
        self.enum_label_catalog.take();
        self.range_catalog.take();
        Ok(())
    }
}

#[cfg(test)]
mod vector_ownership_tests {
    use super::*;
    use crate::sql::vector_catalog::{Installation, State};

    #[test]
    fn missing_legacy_registry_is_distinct_from_new_catalog() {
        let fresh = Catalog::default();
        assert_eq!(fresh.enum_types().vector, State::Absent);
        let encoded = serde_json::to_value(&fresh).unwrap();
        let restored: Catalog = serde_json::from_value(encoded.clone()).unwrap();
        assert_eq!(restored.enum_types().vector, State::Absent);
        let mut legacy = encoded;
        legacy.as_object_mut().unwrap().remove("enums");
        let restored: Catalog = serde_json::from_value(legacy).unwrap();
        assert_eq!(restored.enum_types().vector, State::LegacyBootstrap);
        restored.validate_enum_state().unwrap();
    }

    #[test]
    fn vector_ids_require_allocator_reservation_and_no_relation_collision() {
        let mut catalog = Catalog::default();
        catalog.enums.as_mut().unwrap().vector =
            State::Installed(Installation::new(&[16384, 16385, 16386, 16387, 16388]).unwrap());
        assert!(catalog.validate_enum_state().is_err());
        catalog.next_relation_oid = Some(16389);
        catalog.validate_enum_state().unwrap();
        catalog.relation_oids.insert("occupied".into(), 16385);
        assert!(catalog.validate_enum_state().is_err());
    }
}
