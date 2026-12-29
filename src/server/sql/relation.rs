use super::types::*;

/// Supported lookup contexts; session settings still gate which can be selected.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SearchPath {
    #[default]
    Public,
    Empty,
}

impl SearchPath {
    pub fn public_visible(self, schema: Option<&str>) -> bool {
        schema == Some("public") || (schema.is_none() && self == Self::Public)
    }
}

/// Qualification is separate from identifiers, which may themselves contain dots.
#[derive(Clone, Debug, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationName {
    pub schema: Option<String>,
    pub name: String,
    #[serde(skip)]
    pub(crate) position: Option<usize>,
}

// Locations are ephemeral and never participate in catalog identity.
impl PartialEq for RelationName {
    fn eq(&self, other: &Self) -> bool {
        self.schema == other.schema && self.name == other.name
    }
}
impl PartialOrd for RelationName {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for RelationName {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (&self.schema, &self.name).cmp(&(&other.schema, &other.name))
    }
}

pub(crate) fn unqualified(key: &str) -> &str {
    key.strip_prefix('\u{1f}')
        .and_then(|k| k.split_once(':'))
        .map_or(key, |(_, n)| n)
}

impl RelationName {
    pub fn new(schema: Option<String>, name: String) -> Self {
        Self {
            schema,
            name,
            position: None,
        }
    }

    pub fn catalog_visible(&self) -> bool {
        self.schema.as_deref().is_none_or(|s| s == "pg_catalog")
    }

    pub fn public_visible(&self) -> bool {
        self.schema.as_deref().is_none_or(|s| s == "public")
    }

    pub fn require_public_write(&self) -> Result<()> {
        match self.schema.as_deref() {
            None | Some("public") => Ok(()),
            Some("pg_catalog") => Err(SqlError::new(
                "0A000",
                "writes to pg_catalog are not supported",
            )),
            Some(schema) => Err(SqlError::new(
                "3F000",
                format!("schema \"{schema}\" does not exist"),
            )),
        }
    }
}

impl std::fmt::Display for RelationName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.name.starts_with('\u{1f}') {
            return f.write_str(unqualified(&self.name));
        }
        if let Some(schema) = &self.schema {
            write!(f, "{schema}.")?;
        }
        f.write_str(&self.name)
    }
}
