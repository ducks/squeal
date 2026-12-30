use super::types::*;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_COMMENT_BYTES: usize = 64 * 1024;
pub const TRIGRAM_FUNCTIONS: &[&str] = &["show_trgm", "similarity", "similarity_dist"];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrigramInstallation {
    pub format: u8,
    pub extension_oid: u32,
    pub functions: BTreeMap<String, u32>,
    pub comment: Option<String>,
}

impl TrigramInstallation {
    pub fn new(ids: &[u32]) -> Result<Self> {
        if ids.len() != TRIGRAM_FUNCTIONS.len() + 1 {
            return Err(SqlError::new(
                "XX000",
                "incorrect pg_trgm identity reservation",
            ));
        }
        let value = Self {
            format: 1,
            extension_oid: ids[0],
            functions: TRIGRAM_FUNCTIONS
                .iter()
                .zip(&ids[1..])
                .map(|(name, oid)| ((*name).into(), *oid))
                .collect(),
            comment: Some(
                "text similarity measurement and index searching based on trigrams".into(),
            ),
        };
        value.validate()?;
        Ok(value)
    }
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        std::iter::once(self.extension_oid).chain(self.functions.values().copied())
    }
    pub fn validate(&self) -> Result<()> {
        let invalid = || SqlError::new("54000", "invalid stored pg_trgm installation");
        let mut seen = BTreeSet::new();
        if self.format != 1
            || self.functions.len() != TRIGRAM_FUNCTIONS.len()
            || TRIGRAM_FUNCTIONS
                .iter()
                .any(|name| !self.functions.contains_key(*name))
            || self.ids().any(|oid| oid < 16384 || !seen.insert(oid))
            || self
                .comment
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > MAX_COMMENT_BYTES || s.contains('\0'))
        {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn bytes(&self) -> usize {
        // Covers installed metadata and generated extension/description cache rows.
        4096 + self.comment.as_ref().map_or(0, |s| 8 * s.len() + 128)
            + self.functions.keys().map(|s| s.len() + 192).sum::<usize>()
    }
}

pub const UNACCENT_FUNCTIONS: &[&str] = &["unaccent"];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnaccentInstallation {
    pub format: u8,
    pub extension_oid: u32,
    pub functions: BTreeMap<String, u32>,
    pub comment: Option<String>,
}

impl UnaccentInstallation {
    pub fn new(ids: &[u32]) -> Result<Self> {
        if ids.len() != UNACCENT_FUNCTIONS.len() + 1 {
            return Err(SqlError::new(
                "XX000",
                "incorrect unaccent identity reservation",
            ));
        }
        let value = Self {
            format: 1,
            extension_oid: ids[0],
            functions: UNACCENT_FUNCTIONS
                .iter()
                .zip(&ids[1..])
                .map(|(name, oid)| ((*name).into(), *oid))
                .collect(),
            comment: Some("text search dictionary that removes accents".into()),
        };
        value.validate()?;
        Ok(value)
    }
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        std::iter::once(self.extension_oid).chain(self.functions.values().copied())
    }
    pub fn validate(&self) -> Result<()> {
        let invalid = || SqlError::new("54000", "invalid stored unaccent installation");
        let mut seen = BTreeSet::new();
        if self.format != 1
            || self.functions.len() != UNACCENT_FUNCTIONS.len()
            || UNACCENT_FUNCTIONS
                .iter()
                .any(|name| !self.functions.contains_key(*name))
            || self.ids().any(|oid| oid < 16384 || !seen.insert(oid))
            || self
                .comment
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > MAX_COMMENT_BYTES || s.contains('\0'))
        {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn bytes(&self) -> usize {
        // Covers installed metadata and generated extension/description cache rows.
        4096 + self.comment.as_ref().map_or(0, |s| 8 * s.len() + 128)
            + self.functions.keys().map(|s| s.len() + 192).sum::<usize>()
    }
}

fn default_hstore_comment() -> Option<String> {
    Some("data type for storing sets of (key, value) pairs".into())
}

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
    #[serde(default = "default_hstore_comment")]
    pub comment: Option<String>,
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
            comment: default_hstore_comment(),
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
        if self.comment.as_ref().is_some_and(|text| {
            text.is_empty() || text.len() > MAX_COMMENT_BYTES || text.contains('\0')
        }) {
            return Err(SqlError::new("54000", "invalid stored extension comment"));
        }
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
        // The generated catalog includes every built-in type row and column.
        // Reserve the extension-specific metadata separately.
        super::engine::builtin_type_cache_bytes()
            + 4096
            + self.comment.as_ref().map_or(0, |text| 8 * text.len() + 128)
            + self
                .functions
                .keys()
                .map(|name| 192 + name.len())
                .sum::<usize>()
    }
}
