use super::super::extensions::{
    HSTORE_FUNCTIONS, HstoreInstallation, TRIGRAM_FUNCTIONS, TrigramInstallation,
    UNACCENT_FUNCTIONS, UnaccentInstallation,
};
use super::*;

impl Catalog {
    pub(super) fn create_extension(
        &mut self,
        name: &str,
        schema: Option<&str>,
        if_not_exists: bool,
        path: super::super::SearchPath,
    ) -> Result<()> {
        if !matches!(
            name,
            "btree_gin" | "hstore" | "pg_trgm" | "unaccent" | "vector"
        ) {
            return Err(SqlError::new(
                "0A000",
                format!("extension {name} is not supported"),
            ));
        }
        if self.enum_types().extension_installed(name) {
            if if_not_exists {
                return Ok(());
            }
            return Err(SqlError::new(
                "42710",
                format!("extension \"{name}\" already exists"),
            ));
        }
        let schema = match schema {
            Some(schema) => schema,
            None if path == super::super::SearchPath::Public => "public",
            None => {
                return Err(SqlError::new(
                    "3F000",
                    "no schema has been selected to create in",
                ));
            }
        };
        if schema != "public" {
            return Err(SqlError::new(
                "0A000",
                format!("{name} installation outside public is not supported"),
            ));
        }
        if name == "hstore"
            && (self.tables.contains_key("hstore")
                || self.enum_types().multirange_named("hstore").is_some()
                || self
                    .enum_types()
                    .resolve(Some("public"), "hstore")
                    .is_some())
        {
            return Err(SqlError::new("42710", "type \"hstore\" already exists"));
        }
        let mut candidate = self.clone();
        if name == "vector" {
            self.enum_types().vector.can_install()?;
            for ty in ["vector", "halfvec"] {
                if self.tables.contains_key(ty)
                    || self.sequences.contains_key(ty)
                    || self.enum_types().resolve(Some("public"), ty).is_some()
                    || self.enum_types().multirange_named(ty).is_some()
                {
                    return Err(SqlError::new(
                        "42710",
                        format!("type \"{ty}\" already exists"),
                    ));
                }
            }
        }
        let count = if name == "btree_gin" {
            crate::sql::scalar_gin::COUNT
        } else if name == "hstore" {
            HSTORE_FUNCTIONS.len() + 2
        } else if name == "vector" {
            super::super::vector_catalog::ID_COUNT
        } else if name == "unaccent" {
            UNACCENT_FUNCTIONS.len() + 1
        } else {
            TRIGRAM_FUNCTIONS.len() + 1
        };
        let ids = (0..count)
            .map(|_| candidate.reserve_relation_oid())
            .collect::<Result<Vec<_>>>()?;
        let mut registry = candidate.enum_types().clone();
        if name == "hstore" {
            registry.hstore = Some(HstoreInstallation::new(&ids)?);
        } else if name == "btree_gin" {
            registry.scalar_gin = Some(crate::sql::scalar_gin::Installation {
                extension_oid: ids[0],
                comment: Some("support for indexing common datatypes in GIN".into()),
            });
        } else if name == "vector" {
            registry.vector = super::super::vector_catalog::State::Installed(
                super::super::vector_catalog::Installation::new(&ids)?,
            );
        } else if name == "unaccent" {
            registry.unaccent = Some(UnaccentInstallation::new(&ids)?);
        } else {
            registry.pg_trgm = Some(TrigramInstallation::new(&ids)?);
        }
        candidate.enums = Some(registry);
        candidate.enum_type_catalog.take();
        candidate.routine_catalog.take();
        candidate.extension_catalog.take();
        candidate.column_catalogs = Default::default();
        candidate.description_catalog.take();
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }
    pub(super) fn comment_extension(&mut self, name: &str, comment: Option<String>) -> Result<()> {
        if !self.enum_types().extension_installed(name) {
            return Err(SqlError::new(
                "42704",
                format!("extension \"{name}\" does not exist"),
            ));
        }
        let comment = comment.filter(|text| !text.is_empty());
        let mut candidate = self.clone();
        let registry = candidate.enums.as_mut().expect("installed registry");
        if name == "vector" {
            let super::super::vector_catalog::State::Installed(installation) = &mut registry.vector
            else {
                return Err(limit("missing vector installation"));
            };
            installation.comment = comment;
        } else if name == "btree_gin" {
            registry
                .scalar_gin
                .as_mut()
                .expect("installed extension")
                .comment = comment;
        } else if name == "hstore" {
            registry
                .hstore
                .as_mut()
                .expect("installed extension")
                .comment = comment;
        } else if name == "unaccent" {
            registry
                .unaccent
                .as_mut()
                .expect("installed extension")
                .comment = comment;
        } else {
            registry
                .pg_trgm
                .as_mut()
                .expect("installed extension")
                .comment = comment;
        }
        candidate.description_catalog.take();
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }
    pub(in super::super) fn remap_vector(&mut self, ids: &[u32]) -> Result<()> {
        let mut installation = super::super::vector_catalog::Installation::new(ids)?;
        let registry = self
            .enums
            .as_mut()
            .ok_or_else(|| limit("missing vector registry"))?;
        installation.comment = registry
            .vector
            .installation()
            .ok_or_else(|| limit("missing vector installation"))?
            .comment
            .clone();
        registry.vector = super::super::vector_catalog::State::Installed(installation);
        self.next_relation_oid = Some(
            self.next_relation_oid
                .unwrap_or(0)
                .max(u64::from(*ids.iter().max().expect("checked identities")) + 1),
        );
        self.enum_type_catalog.take();
        self.routine_catalog.take();
        self.extension_catalog.take();
        self.description_catalog.take();
        self.validate()
    }
    pub(in super::super) fn remap_unaccent(&mut self, ids: &[u32]) -> Result<()> {
        let mut installation = UnaccentInstallation::new(ids)?;
        let registry = self
            .enums
            .as_mut()
            .ok_or_else(|| limit("missing unaccent registry"))?;
        let previous = registry
            .unaccent
            .as_ref()
            .ok_or_else(|| limit("missing unaccent installation"))?;
        installation.comment = previous.comment.clone();
        registry.unaccent = Some(installation);
        self.next_relation_oid = Some(
            self.next_relation_oid
                .unwrap_or(0)
                .max(u64::from(*ids.iter().max().expect("checked identities")) + 1),
        );
        self.extension_catalog.take();
        self.description_catalog.take();
        self.validate()
    }
    pub(in super::super) fn remap_trigram(&mut self, ids: &[u32]) -> Result<()> {
        let mut installation = TrigramInstallation::new(ids)?;
        let registry = self
            .enums
            .as_mut()
            .ok_or_else(|| limit("missing pg_trgm registry"))?;
        let previous = registry
            .pg_trgm
            .as_ref()
            .ok_or_else(|| limit("missing pg_trgm installation"))?;
        installation.comment = previous.comment.clone();
        registry.pg_trgm = Some(installation);
        self.next_relation_oid = Some(
            self.next_relation_oid
                .unwrap_or(0)
                .max(u64::from(*ids.iter().max().expect("checked identities")) + 1),
        );
        self.extension_catalog.take();
        self.description_catalog.take();
        self.validate()
    }
    pub(in super::super) fn remap_hstore(&mut self, ids: &[u32]) -> Result<()> {
        let mut installation = HstoreInstallation::new(ids)?;
        let registry = self
            .enums
            .as_mut()
            .ok_or_else(|| limit("missing hstore registry"))?;
        if registry.hstore.is_none() {
            return Err(limit("missing hstore installation"));
        }
        installation.comment = registry
            .hstore
            .as_ref()
            .expect("checked installation")
            .comment
            .clone();
        registry.hstore = Some(installation);
        self.next_relation_oid = Some(
            self.next_relation_oid
                .unwrap_or(0)
                .max(u64::from(*ids.iter().max().expect("checked identities")) + 1),
        );
        self.enum_type_catalog.take();
        self.routine_catalog.take();
        self.extension_catalog.take();
        self.description_catalog.take();
        self.validate()
    }
}
