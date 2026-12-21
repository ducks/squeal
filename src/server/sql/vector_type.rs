use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Descriptor")]
pub struct VectorType {
    pub oid: u32,
    pub dimensions: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptor {
    oid: u32,
    dimensions: Option<u16>,
}

impl TryFrom<Descriptor> for VectorType {
    type Error = &'static str;
    fn try_from(value: Descriptor) -> Result<Self, Self::Error> {
        let ty = Self {
            oid: value.oid,
            dimensions: value.dimensions,
        };
        if ty.valid() {
            Ok(ty)
        } else {
            Err("invalid vector type descriptor")
        }
    }
}

impl VectorType {
    pub fn valid(self) -> bool {
        self.oid >= 16384 && self.dimensions.is_none_or(|d| (1..=16000).contains(&d))
    }
    pub fn with_dimensions(self, dimensions: Option<u16>) -> Self {
        Self { dimensions, ..self }
    }
    pub fn registered(self, registry: &super::enums::Registry) -> bool {
        self.valid()
            && registry
                .vector
                .installation()
                .is_some_and(|i| i.vector_oid == self.oid)
    }
}
