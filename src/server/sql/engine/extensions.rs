use super::super::extensions::{HSTORE_FUNCTIONS, HstoreInstallation};
use super::*;

impl Catalog {
    pub(super) fn create_extension(
        &mut self,
        name: &str,
        schema: Option<&str>,
        if_not_exists: bool,
        path: super::super::SearchPath,
    ) -> Result<()> {
        if name != "hstore" {
            return Err(SqlError::new(
                "0A000",
                format!("extension {name} is not supported"),
            ));
        }
        if self.enum_types().hstore.is_some() {
            if if_not_exists {
                return Ok(());
            }
            return Err(SqlError::new(
                "42710",
                "extension \"hstore\" already exists",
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
                "hstore installation outside public is not supported",
            ));
        }
        if self.tables.contains_key("hstore")
            || self
                .enum_types()
                .resolve(Some("public"), "hstore")
                .is_some()
        {
            return Err(SqlError::new("42710", "type \"hstore\" already exists"));
        }
        let mut candidate = self.clone();
        let ids = (0..HSTORE_FUNCTIONS.len() + 2)
            .map(|_| candidate.reserve_relation_oid())
            .collect::<Result<Vec<_>>>()?;
        let mut registry = candidate.enum_types().clone();
        registry.hstore = Some(HstoreInstallation::new(&ids)?);
        candidate.enums = Some(registry);
        candidate.enum_type_catalog.take();
        candidate.extension_catalog.take();
        candidate.description_catalog.take();
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }
    pub(super) fn comment_extension(&mut self, name: &str, comment: Option<String>) -> Result<()> {
        if name != "hstore" || self.enum_types().hstore.is_none() {
            return Err(SqlError::new(
                "42704",
                format!("extension \"{name}\" does not exist"),
            ));
        }
        let comment = comment.filter(|text| !text.is_empty());
        let mut candidate = self.clone();
        candidate
            .enums
            .as_mut()
            .expect("installed registry")
            .hstore
            .as_mut()
            .expect("installed extension")
            .comment = comment;
        candidate.description_catalog.take();
        candidate.validate()?;
        *self = candidate;
        Ok(())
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
        self.extension_catalog.take();
        self.description_catalog.take();
        self.validate()
    }
}
