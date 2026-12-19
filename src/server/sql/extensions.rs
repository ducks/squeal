use super::types::*;
use std::collections::{BTreeMap, BTreeSet};

pub const HSTORE_FUNCTIONS: &[&str] = &[
    "hstore_cmp",
    "hstore_in",
    "hstore_out",
    "hstore_send",
    "fetchval",
    "exist",
    "defined",
    "hs_contains",
    "hs_concat",
    "delete",
    "hstore",
];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HstoreInstallation {
    pub format: u8,
    pub extension_oid: u32,
    pub type_oid: u32,
    pub functions: BTreeMap<String, u32>,
}
impl HstoreInstallation {
    pub fn new(ids: &[u32]) -> Result<Self> {
        if ids.len() != HSTORE_FUNCTIONS.len() + 2 {
            return Err(SqlError::new(
                "XX000",
                "incorrect hstore identity reservation",
            ));
        }
        let value = Self {
            format: 1,
            extension_oid: ids[0],
            type_oid: ids[1],
            functions: HSTORE_FUNCTIONS
                .iter()
                .zip(&ids[2..])
                .map(|(name, oid)| ((*name).into(), *oid))
                .collect(),
        };
        value.validate()?;
        Ok(value)
    }
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        [self.extension_oid, self.type_oid]
            .into_iter()
            .chain(self.functions.values().copied())
    }
    pub fn validate(&self) -> Result<()> {
        let invalid = || SqlError::new("54000", "invalid stored hstore installation");
        if self.format != 1
            || self.functions.len() != HSTORE_FUNCTIONS.len()
            || HSTORE_FUNCTIONS
                .iter()
                .any(|name| !self.functions.contains_key(*name))
        {
            return Err(invalid());
        }
        let mut seen = BTreeSet::new();
        if self.ids().any(|id| id < 16384 || !seen.insert(id)) {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn bytes(&self) -> usize {
        // Includes fixed metadata/rows of the generated type and extension caches.
        16384
            + self
                .functions
                .keys()
                .map(|name| 192 + name.len())
                .sum::<usize>()
    }
}
