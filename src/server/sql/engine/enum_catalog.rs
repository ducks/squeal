use super::*;

impl Catalog {
    pub(crate) fn enum_types(&self) -> &super::super::enums::Registry {
        self.enums
            .as_ref()
            .unwrap_or_else(|| super::super::enums::empty_registry())
    }
    pub(in super::super) fn enum_type_valid(&self, ty: Type) -> bool {
        match ty {
            Type::Enum(oid) => self.enum_types().definition(oid).is_some(),
            Type::Hstore(oid) => self.enum_types().hstore_oid() == Some(oid),
            Type::Halfvec(identity) => identity.registered(),
            _ => true,
        }
    }
    pub(super) fn validate_enum_state(&self) -> Result<()> {
        self.enum_types().validate()?;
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
            if u64::from(*oid) >= self.next_relation_oid.unwrap_or(0)
                || self.relation_oids.values().any(|value| value == oid)
                || self.tables.contains_key(&definition.name)
            {
                return Err(limit("invalid stored enum identity"));
            }
        }
        Ok(())
    }
    pub(super) fn create_enum(&mut self, name: RelationName, labels: Vec<String>) -> Result<()> {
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
        registry.insert(oid, name, labels)?;
        let bytes = self.metadata_bytes().saturating_add(registry.bytes() * 2);
        if bytes > MAX_BYTES {
            return Err(limit("enum catalog exceeds memory budget"));
        }
        self.reserve_relation_oid()?;
        self.enums = Some(registry);
        self.enum_type_catalog.take();
        Ok(())
    }
    pub(in super::super) fn remap_enum_oid(&mut self, name: &str, oid: u32) -> Result<()> {
        let old = self
            .enum_types()
            .resolve(Some("public"), name)
            .ok_or_else(|| limit("missing created enum"))?;
        if old != oid {
            if self.enum_types().definitions.contains_key(&oid)
                || self.relation_oids.values().any(|value| *value == oid)
            {
                return Err(limit("enum identity collision"));
            }
            let registry = self.enums.as_mut().expect("created enum registry");
            let definition = registry.definitions.remove(&old).expect("resolved enum");
            registry.definitions.insert(oid, definition);
        }
        self.next_relation_oid = Some(self.next_relation_oid.unwrap_or(0).max(u64::from(oid) + 1));
        self.enum_type_catalog.take();
        Ok(())
    }
}
