//! Identity-bearing halfvec descriptors with legacy on-disk decoding.
use serde::{Deserialize, Serialize};

pub const LEGACY_OID: u32 = 8000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct HalfvecType {
    pub oid: u32,
    pub dimensions: Option<u16>,
}

impl HalfvecType {
    pub const fn legacy(dimensions: Option<u16>) -> Self {
        Self {
            oid: LEGACY_OID,
            dimensions,
        }
    }
    pub fn with_dimensions(self, dimensions: Option<u16>) -> Self {
        Self { dimensions, ..self }
    }
    pub fn valid(self) -> bool {
        (self.oid == LEGACY_OID || self.oid >= 16384)
            && self.dimensions.is_none_or(|d| (1..=16000).contains(&d))
    }
    pub fn registered(self, registry: &super::enums::Registry) -> bool {
        self.valid()
            && registry.vector.type_oid(super::vector_catalog::Kind::Half) == Some(self.oid)
    }
}

impl<'de> Deserialize<'de> for HalfvecType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Explicit {
            oid: u32,
            dimensions: Option<u16>,
        }
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Legacy(Option<u16>),
            Explicit(Explicit),
        }
        let value = match Stored::deserialize(deserializer)? {
            Stored::Legacy(dimensions) => Self::legacy(dimensions),
            Stored::Explicit(value) => Self {
                oid: value.oid,
                dimensions: value.dimensions,
            },
        };
        if !value.valid() {
            return Err(serde::de::Error::custom("invalid halfvec type descriptor"));
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{
        bind::{Bound, Kind},
        types::*,
    };

    #[test]
    fn old_types_decode_and_new_types_preserve_identity() {
        for (raw, dim) in [(r#"{"Halfvec":null}"#, None), (r#"{"Halfvec":2}"#, Some(2))] {
            let ty: Type = serde_json::from_str(raw).unwrap();
            assert_eq!(ty, Type::legacy_halfvec(dim));
            assert_eq!(ty.oid(), 8000);
            let encoded = serde_json::to_value(ty).unwrap();
            assert_eq!(encoded["Halfvec"]["oid"], 8000);
            assert_eq!(serde_json::from_value::<Type>(encoded).unwrap(), ty);
        }
        let identity = HalfvecType {
            oid: 16384,
            dimensions: Some(3),
        };
        let ty = Type::Halfvec(identity);
        assert_eq!(ty.oid(), 16384);
        assert_eq!(ty.typmod(), 3);
        assert_eq!(
            ty.base_type(),
            Type::Halfvec(identity.with_dimensions(None))
        );
        assert_eq!(
            serde_json::from_slice::<Type>(&serde_json::to_vec(&ty).unwrap()).unwrap(),
            ty
        );
        assert!(!identity.registered(crate::sql::enums::empty_registry()));
        for raw in [
            r#"{"Halfvec":0}"#,
            r#"{"Halfvec":16001}"#,
            r#"{"Halfvec":{"oid":25,"dimensions":2}}"#,
            r#"{"Halfvec":{"oid":8000,"dimensions":2,"extra":true}}"#,
        ] {
            assert!(serde_json::from_str::<Type>(raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn distinct_and_unregistered_identities_fail_before_use() {
        let registered = Type::legacy_halfvec(Some(2));
        let missing = Type::Halfvec(HalfvecType {
            oid: 16384,
            dimensions: Some(2),
        });
        assert_eq!(
            crate::sql::halfvec_cast::validate_cast(registered, missing)
                .unwrap_err()
                .code,
            "42846"
        );
        assert_eq!(
            crate::sql::parameters::validate(
                &[Type::Halfvec(HalfvecType {
                    oid: 25,
                    dimensions: None
                })],
                &[Value::Null]
            )
            .unwrap_err()
            .code,
            "42704"
        );
        let expr = |ty| Bound {
            ty,
            label: "value".into(),
            kind: Kind::Literal(Value::Null),
        };
        assert_eq!(
            crate::sql::bind::validate_enum_references(
                &expr(missing),
                crate::sql::enums::empty_registry()
            )
            .unwrap_err()
            .code,
            "42704"
        );
        assert_eq!(
            crate::sql::bind::common_type(
                vec![expr(registered), expr(missing)],
                &[1, 2],
                "CASE",
                BindingContext::default()
            )
            .unwrap_err()
            .code,
            "42804"
        );
        let (ty, _) = crate::sql::bind::common_type(
            vec![expr(registered), expr(Type::legacy_halfvec(Some(3)))],
            &[1, 2],
            "CASE",
            BindingContext::default(),
        )
        .unwrap();
        assert_eq!(ty, Type::legacy_halfvec(None));
    }
}
