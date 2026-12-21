use super::types::{Result, SqlError};
use std::collections::BTreeSet;

pub const ID_COUNT: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dense,
    Half,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum State {
    #[default]
    Absent,
    LegacyBootstrap,
    Installed(Installation),
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Installation {
    pub format: u8,
    pub extension_oid: u32,
    pub vector_oid: u32,
    pub halfvec_oid: u32,
    pub vector_input_oid: u32,
    pub halfvec_input_oid: u32,
    pub comment: Option<String>,
}

impl Installation {
    pub fn new(ids: &[u32]) -> Result<Self> {
        let [
            extension_oid,
            vector_oid,
            halfvec_oid,
            vector_input_oid,
            halfvec_input_oid,
        ] = ids
        else {
            return Err(SqlError::new(
                "XX000",
                "incorrect vector identity reservation",
            ));
        };
        let installed = Self {
            format: 1,
            extension_oid: *extension_oid,
            vector_oid: *vector_oid,
            halfvec_oid: *halfvec_oid,
            vector_input_oid: *vector_input_oid,
            halfvec_input_oid: *halfvec_input_oid,
            comment: Some("vector data type and ivfflat and hnsw access methods".into()),
        };
        installed.validate()?;
        Ok(installed)
    }
    pub fn ids(&self) -> [u32; ID_COUNT] {
        [
            self.extension_oid,
            self.vector_oid,
            self.halfvec_oid,
            self.vector_input_oid,
            self.halfvec_input_oid,
        ]
    }
    pub fn validate(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        if self.format != 1
            || self
                .ids()
                .into_iter()
                .any(|oid| oid < 16384 || !seen.insert(oid))
            || self.comment.as_ref().is_some_and(|s| {
                s.is_empty() || s.len() > super::extensions::MAX_COMMENT_BYTES || s.contains('\0')
            })
        {
            return Err(SqlError::new("54000", "invalid stored vector installation"));
        }
        Ok(())
    }
    pub fn bytes(&self) -> usize {
        // Includes the generated type, extension and description catalog rows.
        16384 + self.comment.as_ref().map_or(0, |s| 8 * s.len() + 128)
    }
}

impl State {
    pub fn owns_name(&self, name: &str) -> bool {
        match name {
            "vector" => self.type_oid(Kind::Dense).is_some(),
            "halfvec" => self.type_oid(Kind::Half).is_some(),
            _ => false,
        }
    }
    pub fn legacy() -> Self {
        Self::LegacyBootstrap
    }
    pub fn type_oid(&self, kind: Kind) -> Option<u32> {
        match (self, kind) {
            (Self::Absent, _) | (Self::LegacyBootstrap, Kind::Dense) => None,
            (Self::LegacyBootstrap, Kind::Half) => Some(super::halfvec_type::LEGACY_OID),
            (Self::Installed(i), Kind::Dense) => Some(i.vector_oid),
            (Self::Installed(i), Kind::Half) => Some(i.halfvec_oid),
        }
    }
    pub fn input_oid(&self, kind: Kind) -> Option<u32> {
        match (self, kind) {
            (Self::Absent, _) | (Self::LegacyBootstrap, Kind::Dense) => None,
            (Self::LegacyBootstrap, Kind::Half) => Some(8001),
            (Self::Installed(i), Kind::Dense) => Some(i.vector_input_oid),
            (Self::Installed(i), Kind::Half) => Some(i.halfvec_input_oid),
        }
    }
    pub fn installation(&self) -> Option<&Installation> {
        if let Self::Installed(i) = self {
            Some(i)
        } else {
            None
        }
    }
    pub fn can_install(&self) -> Result<()> {
        match self {
            Self::Absent => Ok(()),
            Self::LegacyBootstrap => Err(SqlError::new("42710", "type \"halfvec\" already exists")),
            Self::Installed(_) => Err(SqlError::new(
                "42710",
                "extension \"vector\" already exists",
            )),
        }
    }
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Installed(i) => i.validate(),
            _ => Ok(()),
        }
    }
    pub fn bytes(&self) -> usize {
        match self {
            Self::Absent => 32,
            Self::LegacyBootstrap => 16384,
            Self::Installed(i) => i.bytes(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_legacy_and_installed_states_have_distinct_identities() {
        let absent = State::default();
        assert_eq!(absent.type_oid(Kind::Half), None);
        assert_eq!(absent.input_oid(Kind::Dense), None);
        absent.can_install().unwrap();
        let legacy = State::LegacyBootstrap;
        assert_eq!(legacy.type_oid(Kind::Half), Some(8000));
        assert_eq!(legacy.input_oid(Kind::Half), Some(8001));
        assert_eq!(legacy.type_oid(Kind::Dense), None);
        assert_eq!(legacy.can_install().unwrap_err().code, "42710");
        let installed =
            State::Installed(Installation::new(&[16384, 16385, 16386, 16387, 16388]).unwrap());
        assert_eq!(installed.type_oid(Kind::Dense), Some(16385));
        assert_eq!(installed.type_oid(Kind::Half), Some(16386));
        assert_eq!(installed.input_oid(Kind::Dense), Some(16387));
        assert_eq!(installed.input_oid(Kind::Half), Some(16388));
        assert_eq!(installed.can_install().unwrap_err().code, "42710");
        for state in [absent, legacy, installed] {
            let bytes = serde_json::to_vec(&state).unwrap();
            assert!(state.bytes() >= bytes.len());
            let restored: State = serde_json::from_slice(&bytes).unwrap();
            restored.validate().unwrap();
            assert_eq!(restored, state);
        }
    }

    #[test]
    fn malformed_installation_metadata_is_rejected() {
        assert!(Installation::new(&[1, 2, 3, 4, 5]).is_err());
        assert!(Installation::new(&[16384; 5]).is_err());
        assert!(Installation::new(&[16384]).is_err());
        let original = Installation::new(&[16384, 16385, 16386, 16387, 16388]).unwrap();
        for comment in [
            Some(String::new()),
            Some("bad\0comment".into()),
            Some("x".repeat(65537)),
        ] {
            let mut i = original.clone();
            i.comment = comment;
            assert!(i.validate().is_err());
        }
        let mut i = original.clone();
        i.format = 2;
        assert!(i.validate().is_err());
        let mut i = original.clone();
        i.vector_oid = i.halfvec_oid;
        assert!(i.validate().is_err());
        let mut i = original;
        i.comment = None;
        i.validate().unwrap();
    }
}
