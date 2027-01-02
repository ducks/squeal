use super::types::*;
mod ordering;
use ordering::Order;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

const MAX_TYPES: usize = 128;
const MAX_LABELS: usize = 128;
const MAX_NAME: usize = 63;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    #[serde(skip)]
    pub(super) row_candidates: BTreeMap<String, u32>,
    #[serde(skip)]
    pub(super) row_columns: BTreeMap<String, Vec<(String, Type)>>,
    #[serde(skip)]
    pub(super) denied_schemas: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) collations: BTreeMap<String, super::collation::Locale>,
    #[serde(default, skip_serializing_if = "super::base::Registry::empty")]
    pub(super) base: super::base::Registry,
    pub definitions: BTreeMap<u32, Definition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hstore: Option<super::extensions::HstoreInstallation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pg_trgm: Option<super::extensions::TrigramInstallation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scalar_gin: Option<super::scalar_gin::Installation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unaccent: Option<super::extensions::UnaccentInstallation>,
    // Missing state belongs to stores written when halfvec was a bootstrap type.
    #[serde(default = "super::vector_catalog::State::legacy")]
    pub vector: super::vector_catalog::State,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub text_domain: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub varchar_domain: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scalar_domain: Option<Type>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_default: Option<super::domains::RowDefault>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub domain_not_null: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_check: Option<super::domains::RangeCheck>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub container_checks: Vec<super::domains::ContainerCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uuid_check: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub int_array_domain: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enum_domain: Option<(u32, BTreeSet<u32>)>,
    pub labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    order: Vec<Order>,
    #[serde(skip)]
    pub(super) pending: BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relation: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    // Serialized field shared by scoped composites and domains.
    pub composite_schema: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub array_oid: Option<u32>,
    // Older catalogs only reserved an array for the multirange.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_array_oid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    range_array_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    companion_array_suffix: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multirange_oid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion_schema: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub label_oids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<super::ranges::Definition>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnumValue {
    pub oid: u32,
    pub ordinal: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    suffix: Vec<u8>,
    pub label: String,
}

pub(super) fn multirange_name(range: &str, supplied: Option<&str>) -> String {
    if let Some(name) = supplied {
        return name.to_owned();
    }
    let mut name = if range.contains("range") {
        range.replacen("range", "multirange", 1)
    } else {
        let mut prefix = range.to_owned();
        while prefix.len() + "_multirange".len() > MAX_NAME {
            prefix.pop();
        }
        format!("{prefix}_multirange")
    };
    while name.len() > MAX_NAME {
        name.pop();
    }
    name
}

impl Definition {
    // The multirange array follows its companion. Composite arrays
    // always share the namespace of the owning type.
    pub(super) fn array_schema(&self) -> Option<&String> {
        self.composite_schema
            .as_ref()
            .or(self.companion_schema.as_ref())
    }

    pub(super) fn companion_name(&self) -> String {
        multirange_name(&self.name, self.companion.as_deref())
    }

    pub(super) fn companion_sql(&self) -> String {
        let name = super::regclass::quote(&self.companion_name());
        self.companion_schema.as_ref().map_or_else(
            || name.clone(),
            |schema| format!("{}.{name}", super::regclass::quote(schema)),
        )
    }

    fn array_identifier(base: &str, n: Option<u32>) -> String {
        let suffix = n.map(|n| format!("_{n}")).unwrap_or_default();
        let mut name = format!("_{base}");
        while name.len() + suffix.len() > MAX_NAME {
            name.pop();
        }
        name + &suffix
    }

    pub(super) fn range_array_name(&self) -> String {
        self.range_array_override
            .clone()
            .unwrap_or_else(|| Self::array_identifier(&self.name, None))
    }

    pub(super) fn array_name(&self) -> String {
        if self.multirange_oid.is_none() {
            return self.range_array_name();
        }
        Self::array_identifier(&self.companion_name(), self.companion_array_suffix)
    }

    pub(super) fn assign_ids(&mut self, oid: u32) -> Result<()> {
        if let Some(range) = self.range {
            let offset = if range.has_companion() { 3 } else { 1 };
            self.range_array_oid = Some(
                oid.checked_add(offset)
                    .ok_or_else(|| SqlError::new("54000", "range array OID space exhausted"))?,
            );
        }
        if self
            .range
            .is_some_and(super::ranges::Definition::has_companion)
        {
            self.array_oid =
                Some(oid.checked_add(2).ok_or_else(|| {
                    SqlError::new("54000", "multirange array OID space exhausted")
                })?);
            self.multirange_oid = Some(
                oid.checked_add(1)
                    .ok_or_else(|| SqlError::new("54000", "range OID space exhausted"))?,
            );
        } else if self.range.is_none() {
            let last = oid
                .checked_add(1 + self.labels.len() as u32)
                .ok_or_else(|| SqlError::new("54000", "enum OID space exhausted"))?;
            self.array_oid = Some(oid + 1);
            self.label_oids = ((oid + 1)..last).map(|id| id + 1).collect();
        }
        Ok(())
    }
}

pub fn empty_registry() -> &'static Registry {
    static EMPTY: OnceLock<Registry> = OnceLock::new();
    EMPTY.get_or_init(Registry::default)
}

impl Registry {
    pub fn extension_installed(&self, name: &str) -> bool {
        match name {
            "hstore" => self.hstore.is_some(),
            "pg_trgm" => self.pg_trgm.is_some(),
            "btree_gin" => self.scalar_gin.is_some(),
            "unaccent" => self.unaccent.is_some(),
            "vector" => self.vector.installation().is_some(),
            _ => false,
        }
    }
    pub fn hstore_oid(&self) -> Option<u32> {
        self.hstore
            .as_ref()
            .map(|installation| installation.type_oid)
    }
    pub fn resolve(&self, schema: Option<&str>, name: &str) -> Option<u32> {
        let schema = schema.filter(|s| *s != "public");
        self.definitions.iter().find_map(|(oid, definition)| {
            (definition.name == name && definition.composite_schema.as_deref() == schema)
                .then_some(*oid)
        })
    }

    fn extension_type(&self, name: &str) -> bool {
        use super::vector_catalog::Kind;
        match name {
            "hstore" => self.hstore_oid().is_some(),
            "vector" => self.vector.type_oid(Kind::Dense).is_some(),
            "halfvec" => self.vector.type_oid(Kind::Half).is_some(),
            _ => false,
        }
    }

    // PostgreSQL installs the constructor functions in the range's
    // namespace even when its companion type lives in a different one.
    pub fn multirange_constructor(
        &self,
        name: &str,
    ) -> Option<super::ranges::multirange::MultiKind> {
        self.definitions.values().find_map(|d| {
            let mid = d.multirange_oid?;
            (d.companion_name() == name).then(|| self.multirange(mid))?
        })
    }
    pub fn multirange_named(&self, name: &str) -> Option<super::ranges::multirange::MultiKind> {
        self.multirange_in(None, name)
    }
    pub fn multirange_in(
        &self,
        schema: Option<&str>,
        name: &str,
    ) -> Option<super::ranges::multirange::MultiKind> {
        let schema = schema.filter(|s| *s != "public");
        self.definitions.values().find_map(|d| {
            let mid = d.multirange_oid?;
            (d.companion_schema.as_deref() == schema && d.companion_name() == name)
                .then(|| self.multirange(mid))?
        })
    }
    pub fn multirange(&self, oid: u32) -> Option<super::ranges::multirange::MultiKind> {
        let base = oid.checked_sub(1)?;
        use super::ranges::{Definition, multirange::MultiKind};
        let d = self.definitions.get(&base)?;
        if d.multirange_oid != Some(oid) {
            return None;
        }
        match d.range? {
            Definition::TextC => Some(MultiKind::Text(base)),
            def if def.has_companion() => Some(MultiKind::User(base, def)),
            _ => None,
        }
    }
    pub(super) fn array_element(&self, oid: u32) -> Option<super::array::Element> {
        if let Some(def) = self.definitions.get(&oid) {
            if self.base.composites.contains_key(&oid) {
                return Some(super::array::Element::Composite(oid, def.array_oid?));
            }
            if let Some(mid) = def.multirange_oid {
                return Some(super::array::Element::UserMultiRange(
                    self.multirange(mid)?,
                    def.array_oid?,
                ));
            }
        }
        if let Some(d) = self.domain(oid) {
            return Some(super::array::Element::Domain(d));
        }
        self.definition(oid)?
            .array_oid
            .map(|array| super::array::Element::Enum(oid, array))
    }
    pub fn enum_array(&self, array: u32) -> Option<super::array::Element> {
        self.definitions.iter().find_map(|(&oid, def)| {
            if def.array_oid == Some(array) {
                self.array_element(oid)
            } else {
                None
            }
        })
    }
    pub fn definition(&self, oid: u32) -> Option<&Definition> {
        self.definitions.get(&oid).filter(|d| {
            !self.base.types.contains_key(&oid)
                && !self.base.composites.contains_key(&oid)
                && d.range.is_none()
                && !d.text_domain
                && !d.varchar_domain
                && d.scalar_domain.is_none()
                && !d.int_array_domain
                && d.enum_domain.is_none()
        })
    }
    pub fn domain(&self, oid: u32) -> Option<super::domains::Domain> {
        let d = self.definitions.get(&oid)?;
        if let Some((base, _)) = &d.enum_domain {
            return Some(super::domains::Domain::UserEnum(oid, *base));
        }
        if let Some(Type::Base(base)) = d.scalar_domain {
            return Some(super::domains::Domain::UserBase(oid, base));
        }
        if let Some(Type::Composite(base)) = d.scalar_domain {
            return Some(super::domains::Domain::UserComposite(oid, base));
        }
        if d.scalar_domain == Some(Type::Int4) {
            return Some(super::domains::Domain::UserInt4(oid));
        }
        if d.scalar_domain == Some(Type::Int4Range) {
            return Some(super::domains::Domain::UserInt4Range(oid));
        }
        if d.scalar_domain == Some(Type::Int4MultiRange) {
            return Some(super::domains::Domain::UserInt4MultiRange(oid));
        }
        if d.scalar_domain == Some(Type::Uuid) {
            return Some(super::domains::Domain::UserUuid(oid));
        }
        if d.scalar_domain == Some(Type::TsVector) {
            return Some(super::domains::Domain::UserTsVector(oid));
        }
        if d.scalar_domain == Some(Type::Bool) {
            return Some(super::domains::Domain::UserBool(oid));
        }
        if d.scalar_domain == Some(Type::Date) {
            return Some(super::domains::Domain::UserDate(oid));
        }
        if d.varchar_domain {
            return Some(super::domains::Domain::UserVarchar(oid));
        }
        if d.int_array_domain {
            Some(super::domains::Domain::UserIntArray(oid))
        } else {
            d.text_domain
                .then_some(super::domains::Domain::UserText(oid))
        }
    }
    pub fn valid_domain(&self, ty: Type) -> bool {
        match ty {
            Type::Array(e @ super::array::Element::UserMultiRange(kind, _)) => {
                self.array_element(kind.range().oid() as u32) == Some(e)
            }
            Type::Base(id) => self.base.types.contains_key(&id),
            Type::Composite(id) => self.base.composites.contains_key(&id),
            Type::Array(e @ super::array::Element::Composite(id, _)) => {
                self.array_element(id) == Some(e)
            }
            Type::Domain(d) | Type::Array(super::array::Element::Domain(d)) => match d {
                super::domains::Domain::UserEnum(oid, _)
                | super::domains::Domain::UserComposite(oid, _)
                | super::domains::Domain::UserBase(oid, _)
                | super::domains::Domain::UserInt4(oid)
                | super::domains::Domain::UserInt4Range(oid)
                | super::domains::Domain::UserInt4MultiRange(oid)
                | super::domains::Domain::UserTsVector(oid)
                | super::domains::Domain::UserUuid(oid)
                | super::domains::Domain::UserBool(oid)
                | super::domains::Domain::UserDate(oid)
                | super::domains::Domain::UserVarchar(oid)
                | super::domains::Domain::UserText(oid)
                | super::domains::Domain::UserIntArray(oid) => self.domain(oid) == Some(d),
                _ => true,
            },
            _ => true,
        }
    }
    pub fn range(&self, oid: u32) -> Option<super::ranges::Kind> {
        self.definitions
            .get(&oid)?
            .range
            .map(|d| super::ranges::Kind::User(oid, d))
    }

    pub(super) fn has_extension_catalog(&self) -> bool {
        self.hstore.is_some()
            || self.pg_trgm.is_some()
            || self.scalar_gin.is_some()
            || self.unaccent.is_some()
            || self.vector.installation().is_some()
    }

    pub fn bytes(&self) -> usize {
        // Installed extensions materialize a per-catalog copy of builtin descriptions.
        let descriptions = if self.has_extension_catalog() {
            super::engine::builtin_description_cache_bytes()
        } else {
            0
        };
        descriptions
            + self.collations.keys().map(|k| k.len() + 64).sum::<usize>()
            + self.base.bytes()
            + self.hstore.as_ref().map_or(0, |h| h.bytes())
            + self.pg_trgm.as_ref().map_or(0, |t| t.bytes())
            + self
                .scalar_gin
                .as_ref()
                .map_or(0, |g| 64 + g.comment.as_ref().map_or(0, String::len))
            + self.unaccent.as_ref().map_or(0, |u| u.bytes())
            + self.vector.bytes()
            + self
                .definitions
                .values()
                .map(|definition| {
                    272 + definition.name.len()
                        + definition.row_default.as_ref().map_or(0, |d| d.bytes())
                        + definition
                            .container_checks
                            .iter()
                            .map(|c| c.bytes())
                            .sum::<usize>()
                        + definition.array_schema().map_or(0, String::len)
                        + definition.companion.as_ref().map_or(0, String::len)
                        + definition
                            .range_array_override
                            .as_ref()
                            .map_or(0, String::len)
                        + definition.order_bytes()
                        + definition.label_oids.len() * 4
                        + definition
                            .enum_domain
                            .as_ref()
                            .map_or(0, |(_, ids)| ids.len() * 16)
                        + definition
                            .labels
                            .iter()
                            .map(|label| label.len() + 48)
                            .sum::<usize>()
                })
                .sum::<usize>()
    }

    pub fn validate(&self) -> Result<()> {
        let invalid = || SqlError::new("54000", "invalid stored enum registry");
        if self.collations.len() > 128
            || self
                .collations
                .keys()
                .any(|n| n.is_empty() || n.len() > 63 || n.contains('\0'))
        {
            return Err(invalid());
        }
        self.vector.validate()?;
        if let Some(g) = &self.scalar_gin {
            if g.extension_oid < 16384
                || g.extension_oid
                    .checked_add(super::scalar_gin::COUNT as u32)
                    .is_none()
                || g.comment.as_ref().is_some_and(|s| {
                    s.is_empty()
                        || s.contains('\0')
                        || s.len() > super::extensions::MAX_COMMENT_BYTES
                })
                || g.ids().any(|id| {
                    self.definitions.contains_key(&id)
                        || self
                            .vector
                            .installation()
                            .is_some_and(|v| v.ids().contains(&id))
                        || self
                            .unaccent
                            .as_ref()
                            .is_some_and(|v| v.ids().any(|i| i == id))
                        || self
                            .pg_trgm
                            .as_ref()
                            .is_some_and(|v| v.ids().any(|i| i == id))
                        || self
                            .hstore
                            .as_ref()
                            .is_some_and(|v| v.ids().any(|i| i == id))
                })
            {
                return Err(invalid());
            }
        }
        if let Some(vector) = self.vector.installation() {
            if vector.ids().into_iter().any(|oid| {
                self.definitions.contains_key(&oid)
                    || self
                        .hstore
                        .as_ref()
                        .is_some_and(|h| h.ids().any(|id| id == oid))
                    || self
                        .pg_trgm
                        .as_ref()
                        .is_some_and(|t| t.ids().any(|id| id == oid))
                    || self
                        .unaccent
                        .as_ref()
                        .is_some_and(|u| u.ids().any(|id| id == oid))
            }) || self
                .definitions
                .values()
                .any(|d| matches!(d.name.as_str(), "vector" | "halfvec"))
            {
                return Err(invalid());
            }
        }
        if let Some(unaccent) = &self.unaccent {
            unaccent.validate()?;
            if unaccent.ids().any(|oid| {
                self.definitions.contains_key(&oid)
                    || self
                        .pg_trgm
                        .as_ref()
                        .is_some_and(|t| t.ids().any(|id| id == oid))
                    || self
                        .hstore
                        .as_ref()
                        .is_some_and(|h| h.ids().any(|id| id == oid))
            }) {
                return Err(invalid());
            }
        }
        if let Some(trigram) = &self.pg_trgm {
            trigram.validate()?;
            if trigram.ids().any(|oid| {
                self.definitions.contains_key(&oid)
                    || self
                        .hstore
                        .as_ref()
                        .is_some_and(|h| h.ids().any(|id| id == oid))
            }) {
                return Err(invalid());
            }
        }
        if let Some(hstore) = &self.hstore {
            hstore.validate()?;
            if hstore.ids().any(|oid| self.definitions.contains_key(&oid))
                || self.definitions.values().any(|d| d.name == "hstore")
            {
                return Err(invalid());
            }
        }
        if self.definitions.len() > MAX_TYPES {
            return Err(invalid());
        }
        let mut identities = self.definitions.keys().copied().collect::<BTreeSet<_>>();
        let mut names = BTreeSet::new();
        let mut constructors = BTreeSet::new();
        for (oid, definition) in &self.definitions {
            if let Some(value) = &definition.row_default {
                let Some(Type::Composite(base)) = definition.scalar_domain else {
                    return Err(invalid());
                };
                value.evaluate(base, self)?;
            }
            if let Some(super::ranges::Definition::Int4Composite(id, width)) = definition.range {
                let fields = self.base.composites.get(&id).ok_or_else(invalid)?;
                if id == *oid
                    || width == 0
                    || fields.len() != usize::from(width)
                    || fields.iter().any(|(_, ty)| *ty != Type::Int4)
                {
                    return Err(invalid());
                }
            }
            if *oid < 16384
                || definition.name.is_empty()
                || (definition.name == "halfvec"
                    && self
                        .vector
                        .type_oid(super::vector_catalog::Kind::Half)
                        .is_some())
                || definition.name.len() > MAX_NAME
                || definition.name.contains('\0')
                || !names.insert((
                    definition.composite_schema.as_ref(),
                    definition.name.clone(),
                ))
                || matches!(definition.range, Some(super::ranges::Definition::Int4Domain(base))
                    if self.domain(base) != Some(super::domains::Domain::UserInt4(base))
                    || self.definitions.get(&base).is_some_and(|d|d.domain_not_null || !d.container_checks.is_empty()))
                || (definition.range.is_some() && !definition.labels.is_empty())
                || definition
                    .enum_domain
                    .as_ref()
                    .is_some_and(|(base, allowed)| {
                        definition.varchar_domain
                            || definition.text_domain
                            || definition.int_array_domain
                            || allowed.is_empty()
                            || allowed.len() > MAX_LABELS
                            || !self
                                .definition(*base)
                                .is_some_and(|d| allowed.iter().all(|id| d.label_oids.contains(id)))
                    })
                || (definition.domain_not_null && definition.scalar_domain != Some(Type::Int4))
                || definition.container_checks.len() > 32
                || definition.container_checks.iter().any(|c| {
                    !self
                        .domain(*oid)
                        .is_some_and(|d| c.valid(d.base(), Some(self)))
                })
                || matches!(definition.scalar_domain,Some(Type::Composite(id)) if !self.base.composites.contains_key(&id))
                || matches!(definition.scalar_domain, Some(ty @ Type::Base(_)) if !matches!(self.base.layout(ty),Ok(super::base::Layout::Text | super::base::Layout::Varchar)))
                || (definition.uuid_check.is_some() && definition.scalar_domain != Some(Type::Uuid))
                || (definition.range_check.is_some()
                    && !matches!(
                        definition.scalar_domain,
                        Some(Type::Int4Range | Type::Int4MultiRange)
                    ))
                || definition.scalar_domain.is_some_and(|ty| {
                    !matches!(
                        ty,
                        Type::Date
                            | Type::Base(_)
                            | Type::Composite(_)
                            | Type::Bool
                            | Type::Int4
                            | Type::Int4Range
                            | Type::Int4MultiRange
                            | Type::TsVector
                            | Type::Uuid
                    ) || definition.enum_domain.is_some()
                        || definition.varchar_domain
                        || definition.text_domain
                        || definition.int_array_domain
                })
                || (definition.varchar_domain
                    && (definition.text_domain || definition.int_array_domain))
                || (definition.text_domain && definition.int_array_domain)
                || ((definition.scalar_domain.is_some()
                    || definition.varchar_domain
                    || definition.text_domain
                    || definition.int_array_domain
                    || definition.enum_domain.is_some())
                    && (!definition.labels.is_empty()
                        || definition.range.is_some()
                        || definition.array_oid != oid.checked_add(1)))
                || definition.labels.len() > MAX_LABELS
            {
                return Err(invalid());
            }
            if !definition.order_valid()
                || (definition.relation.is_some()
                    && (!self.base.composites.contains_key(oid) || definition.array_oid.is_none()))
            {
                return Err(invalid());
            }
            if definition.range_array_override.as_ref().is_some_and(|s| {
                !s.starts_with('_')
                    || s.len() > MAX_NAME
                    || s.contains('\0')
                    || definition.range_array_oid.is_none()
            }) || definition
                .companion_array_suffix
                .is_some_and(|n| n == 0 || definition.multirange_oid.is_none())
            {
                return Err(invalid());
            }
            if let Some(id) = definition.range_array_oid {
                let range = definition.range.ok_or_else(invalid)?;
                let offset = if range.has_companion() { 3 } else { 1 };
                if oid.checked_add(offset) != Some(id)
                    || !names.insert((None, definition.range_array_name()))
                {
                    return Err(invalid());
                }
            }
            if definition.array_oid.is_some() {
                if (definition.range.is_some()
                    && (definition.multirange_oid.is_none()
                        || definition.array_oid != oid.checked_add(2)))
                    || definition.label_oids.len() != definition.labels.len()
                    || !names.insert((definition.array_schema(), definition.array_name()))
                {
                    return Err(invalid());
                }
            } else if !definition.label_oids.is_empty() {
                return Err(invalid());
            }
            if definition.companion.as_ref().is_some_and(|name| {
                definition.multirange_oid.is_none()
                    || name.is_empty()
                    || name.len() > MAX_NAME
                    || name.contains('\0')
                    || name.starts_with('\u{1f}')
            }) {
                return Err(invalid());
            }
            if let Some(schema) = definition.array_schema() {
                if (definition.composite_schema.is_some()
                    && ((definition.relation.is_some() == self.domain(*oid).is_some())
                        || definition.companion_schema.is_some()))
                    || (definition.companion_schema.is_some() && definition.companion.is_none())
                    || schema.is_empty()
                    || schema.len() > MAX_NAME
                    || schema.contains('\0')
                    || matches!(
                        schema.as_str(),
                        "public" | "pg_catalog" | "information_schema" | "pg_temp"
                    )
                {
                    return Err(invalid());
                }
            }
            if let Some(mid) = definition.multirange_oid {
                if !definition
                    .range
                    .is_some_and(super::ranges::Definition::has_companion)
                    || oid.checked_add(1) != Some(mid)
                    || !constructors.insert(definition.companion_name())
                    || (definition.companion_schema.is_none()
                        && self.extension_type(&definition.companion_name()))
                    || !names.insert((
                        definition.companion_schema.as_ref(),
                        definition.companion_name(),
                    ))
                {
                    return Err(invalid());
                }
            }
            for id in definition
                .array_oid
                .into_iter()
                .chain(definition.multirange_oid)
                .chain(definition.range_array_oid)
                .chain(definition.label_oids.iter().copied())
                .chain(definition.relation)
            {
                if id < 16384
                    || self
                        .scalar_gin
                        .as_ref()
                        .is_some_and(|g| g.ids().any(|i| i == id))
                    || !identities.insert(id)
                    || self
                        .vector
                        .installation()
                        .is_some_and(|v| v.ids().contains(&id))
                    || self
                        .hstore
                        .as_ref()
                        .is_some_and(|v| v.ids().any(|i| i == id))
                    || self
                        .pg_trgm
                        .as_ref()
                        .is_some_and(|v| v.ids().any(|i| i == id))
                    || self
                        .unaccent
                        .as_ref()
                        .is_some_and(|v| v.ids().any(|i| i == id))
                {
                    return Err(invalid());
                }
            }
            let mut labels = BTreeSet::new();
            for label in &definition.labels {
                if label.len() > MAX_NAME || label.contains('\0') || !labels.insert(label) {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn insert(&mut self, oid: u32, name: String, labels: Vec<String>) -> Result<()> {
        self.insert_type(oid, name, labels, None, None)
    }

    pub fn insert_type(
        &mut self,
        oid: u32,
        name: String,
        labels: Vec<String>,
        registration: Option<(
            super::ranges::Definition,
            Option<super::relation::RelationName>,
        )>,
        composite_schema: Option<String>,
    ) -> Result<()> {
        let (range, supplied) = registration.map_or((None, None), |(def, name)| (Some(def), name));
        let schema = supplied
            .as_ref()
            .and_then(|n| n.schema.clone())
            .filter(|s| s != "public");
        let supplied = supplied.map(|n| n.name);
        if self.vector.installation().is_some_and(|v| {
            v.ids().contains(&oid) || matches!(name.as_str(), "vector" | "halfvec")
        }) {
            return Err(SqlError::new(
                "42710",
                "vector type identity already exists",
            ));
        }
        if self
            .hstore_oid()
            .is_some_and(|id| id == oid || name == "hstore")
        {
            return Err(SqlError::new(
                "42710",
                "hstore type identity already exists",
            ));
        }
        if (name == "halfvec"
            && self
                .vector
                .type_oid(super::vector_catalog::Kind::Half)
                .is_some())
            || self.resolve(composite_schema.as_deref(), &name).is_some()
            || self
                .multirange_in(composite_schema.as_deref(), &name)
                .is_some()
        {
            return Err(SqlError::new(
                "42710",
                format!("type \"{name}\" already exists"),
            ));
        }
        if let (Some(schema), Some(companion)) = (&schema, &supplied) {
            if self.multirange_in(Some(schema), companion).is_some() {
                return Err(SqlError::new(
                    "42710",
                    format!(r#"type "{companion}" already exists"#),
                ));
            }
        } else if range.is_some_and(super::ranges::Definition::has_companion) {
            let companion = multirange_name(&name, supplied.as_deref());
            if supplied.is_some() && companion == name {
                let index = "pg_type_typname_nsp_index";
                let mut duplicate = SqlError::new(
                    "23505",
                    format!(r#"duplicate key value violates unique constraint "{index}""#),
                )
                .detail(format!(
                    "Key (typname, typnamespace)=({name}, 2200) already exists."
                ));
                duplicate.constraint = Some(index.to_owned().into());
                return Err(duplicate);
            }
            if companion == name
                || self.extension_type(&companion)
                || self.resolve(None, &companion).is_some()
                || self.multirange_named(&companion).is_some()
                || self
                    .definitions
                    .values()
                    .any(|d| d.array_oid.is_some() && d.array_name() == companion)
            {
                let conflict =
                    SqlError::new("42710", format!("type \"{companion}\" already exists"));
                return Err(if supplied.is_some() {
                    conflict
                } else {
                    conflict.detail(format!("Failed while creating a multirange type for type \"{name}\"."))
                        .hint("You can manually specify a multirange type name using the \"multirange_type_name\" attribute.")
                });
            }
        }
        if range.is_some_and(super::ranges::Definition::has_companion) {
            let companion = multirange_name(&name, supplied.as_deref());
            if self.multirange_constructor(&companion).is_some() {
                return Err(SqlError::new(
                    "42723",
                    format!(r#"function "{companion}" already exists with same argument types"#),
                ));
            }
        }
        if self.definitions.len() >= MAX_TYPES {
            return Err(SqlError::new("54000", "enum type count limit exceeded"));
        }
        if labels.len() > MAX_LABELS {
            return Err(SqlError::new("54000", "enum label count limit exceeded"));
        }
        if name.is_empty() || name.len() > MAX_NAME || name.contains('\0') {
            return Err(SqlError::new(
                "42622",
                "enum type name exceeds supported identifier limits",
            ));
        }
        if oid < 16384 || self.definitions.contains_key(&oid) {
            return Err(SqlError::new(
                "XX000",
                "invalid allocated enum type identity",
            ));
        }
        let mut seen = BTreeSet::new();
        for label in &labels {
            if label.len() > MAX_NAME {
                return Err(
                    SqlError::new("42602", format!("invalid enum label \"{label}\""))
                        .detail("Labels must be 63 bytes or less."),
                );
            }
            if label.contains('\0') {
                return Err(SqlError::new(
                    "22021",
                    "invalid byte sequence for encoding UTF8: 0x00",
                ));
            }
            if !seen.insert(label) {
                return Err(SqlError::new(
                    "23505",
                    "duplicate key value violates unique constraint \"pg_enum_typid_label_index\"",
                )
                .detail(format!(
                    "Key (enumtypid, enumlabel)=({oid}, {label}) already exists."
                )));
            }
        }
        self.definitions.insert(
            oid,
            Definition {
                text_domain: false,
                varchar_domain: false,
                scalar_domain: None,
                row_default: None,
                range_check: None,
                domain_not_null: false,
                container_checks: vec![],
                uuid_check: None,
                int_array_domain: false,
                enum_domain: None,
                order: Vec::new(),
                pending: BTreeSet::new(),
                relation: None,
                array_oid: None,
                range_array_oid: None,
                range_array_override: None,
                companion_array_suffix: None,
                multirange_oid: None,
                companion: supplied,
                companion_schema: schema,
                composite_schema,
                label_oids: Vec::new(),
                name,
                labels,
                range,
            },
        );
        if self.definitions[&oid].composite_schema.is_none() {
            self.reserve_range_arrays(oid);
        }
        Ok(())
    }

    // A user-supplied name can displace an automatically named array.
    // Preserve the chosen name even when that user type is dropped.
    fn reserve_range_arrays(&mut self, oid: u32) {
        let mut used = BTreeSet::new();
        for (&id, d) in &self.definitions {
            if d.composite_schema.is_some() {
                continue;
            }
            used.insert(d.name.clone());
            if d.companion_schema.is_none() {
                if d.range
                    .is_some_and(super::ranges::Definition::has_companion)
                {
                    used.insert(d.companion_name());
                }
                if id != oid && d.array_oid.is_some() {
                    used.insert(d.array_name());
                }
            }
        }
        let mut displaced = Vec::new();
        for (&id, d) in &mut self.definitions {
            if id != oid && d.range_array_oid.is_some() && !used.insert(d.range_array_name()) {
                displaced.push(d);
            }
        }
        for d in displaced {
            let old = d.range_array_name();
            d.range_array_override = Some(Self::free_array(&mut used, &old).0);
        }
        let new = self.definitions.get_mut(&oid).expect("new type");
        if let Some(range) = new.range {
            let (name, suffix) = Self::free_array(&mut used, &new.name);
            if suffix.is_some() {
                new.range_array_override = Some(name);
            }
            if range.has_companion() && new.companion_schema.is_none() {
                new.companion_array_suffix = Self::free_array(&mut used, &new.companion_name()).1;
            }
        }
    }

    fn free_array(used: &mut BTreeSet<String>, base: &str) -> (String, Option<u32>) {
        let mut n = 0;
        loop {
            let suffix = (n > 0).then_some(n);
            let name = Definition::array_identifier(base, suffix);
            if used.insert(name.clone()) {
                return (name, suffix);
            }
            n += 1;
        }
    }
}

impl EnumValue {
    pub fn output(&self) -> String {
        self.label.clone()
    }
    pub fn bytes(&self) -> usize {
        self.label.len() + self.suffix.len() + 72
    }
}

#[cfg(test)]
fn input(label: &str, oid: u32, registry: &Registry) -> Result<EnumValue> {
    input_with_path(label, oid, registry, super::SearchPath::Public)
}

pub fn input_with_path(
    label: &str,
    oid: u32,
    registry: &Registry,
    path: super::SearchPath,
) -> Result<EnumValue> {
    let definition = registry.definition(oid).ok_or_else(|| {
        SqlError::new("42704", format!("enum type with OID {oid} does not exist"))
    })?;
    let ordinal = definition
        .labels
        .iter()
        .position(|candidate| candidate == label)
        .ok_or_else(|| {
            SqlError::new(
                "22P02",
                format!(
                    "invalid input value for enum {}: \"{label}\"",
                    if path == super::SearchPath::Empty {
                        format!("public.{}", quote_name(&definition.name))
                    } else {
                        quote_name(&definition.name)
                    }
                ),
            )
        })?;
    definition.value(oid, ordinal, path)
}

pub(super) fn valid_members(value: &Value, registry: &Registry) -> bool {
    match value {
        Value::Enum(v) => valid_value(v, registry),
        Value::Array(a) if matches!(a.element, super::array::Element::Enum(..)) => {
            a.values.iter().all(|v| match v {
                Value::Null => true,
                Value::Enum(v) => valid_value(v, registry),
                _ => false,
            })
        }
        _ => true,
    }
}

pub fn valid_value(value: &EnumValue, registry: &Registry) -> bool {
    registry
        .definition(value.oid)
        .is_some_and(|def| def.position(value).is_some())
}

fn quote_name(name: &str) -> String {
    let simple = !name.is_empty()
        && name
            .bytes()
            .enumerate()
            .all(|(i, c)| c == b'_' || c.is_ascii_lowercase() || (i > 0 && c.is_ascii_digit()))
        && !super::keywords::QUOTED.contains(&name);
    if simple {
        name.into()
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if !matches!(source, Type::Enum(_) | Type::AnyEnum)
        && !matches!(target, Type::Enum(_) | Type::AnyEnum)
    {
        return Ok(());
    }
    if source == target
        || matches!(
            (source, target),
            (Type::Unknown | Type::Text | Type::Name, Type::Enum(_))
                | (Type::Enum(_) | Type::AnyEnum, Type::Text | Type::Name)
                | (Type::Unknown, Type::AnyEnum)
        )
    {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!(
            "cannot cast type {} to {}",
            source.display_name(),
            target.display_name()
        ),
    ))
}

pub fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    validate_cast(source, target)?;
    let registry = context.enums.unwrap_or_else(|| empty_registry());
    if let Type::Enum(oid) = target {
        if registry.definition(oid).is_none() {
            return Err(SqlError::new(
                "42704",
                format!("enum type with OID {oid} does not exist"),
            ));
        }
    }
    if value == Value::Null {
        return Ok(value);
    }
    if source == Type::AnyEnum && target == Type::AnyEnum {
        return Ok(value);
    }
    match (value, target) {
        (_, Type::AnyEnum) => Err(SqlError::new(
            "0A000",
            "cannot accept a value of type anyenum",
        )),
        (Value::Text(label), Type::Enum(oid)) => Ok(Value::Enum(input_with_path(
            &label,
            oid,
            registry,
            context.search_path,
        )?)),
        (Value::Enum(value), Type::Enum(oid))
            if value.oid == oid && valid_value(&value, registry) =>
        {
            Ok(Value::Enum(value))
        }
        (Value::Enum(value), Type::Text | Type::Name | Type::Varchar(_))
            if valid_value(&value, registry) =>
        {
            cast_context(
                Value::Text(value.label),
                Type::Text,
                target,
                explicit,
                context,
            )
        }
        _ => Err(SqlError::new("XX000", "invalid enum conversion")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_text_range_keeps_neighboring_identity() {
        let mut registry = Registry::default();
        registry
            .insert_type(
                16384,
                "span".into(),
                vec![],
                Some((super::super::ranges::Definition::TextC, None)),
                None,
            )
            .unwrap();
        registry.insert(16385, "neighbor".into(), vec![]).unwrap();
        let old = serde_json::to_string(&registry).unwrap();
        assert!(!old.contains("multirange_oid"));
        let mut restored: Registry = serde_json::from_str(&old).unwrap();
        restored.validate().unwrap();
        assert!(restored.multirange_named("span_multirange").is_none());
        assert!(restored.multirange(16385).is_none());
        restored
            .definitions
            .get_mut(&16384)
            .unwrap()
            .assign_ids(16384)
            .unwrap();
        assert!(restored.validate().is_err());
    }
    #[test]
    fn vector_ownership_survives_serialization_and_rejects_collisions() {
        use super::super::vector_catalog::{Installation, State};
        let old: Registry = serde_json::from_str(r#"{"definitions":{}}"#).unwrap();
        assert_eq!(old.vector, State::LegacyBootstrap);
        let fresh = Registry::default();
        assert_eq!(fresh.vector, State::Absent);
        for registry in [old, fresh] {
            let encoded = serde_json::to_vec(&registry).unwrap();
            let restored: Registry = serde_json::from_slice(&encoded).unwrap();
            assert_eq!(restored, registry);
            restored.validate().unwrap();
        }
        let mut registry = Registry {
            vector: State::Installed(
                Installation::new(&[16384, 16385, 16386, 16387, 16388]).unwrap(),
            ),
            ..Default::default()
        };
        registry.validate().unwrap();
        assert!(registry.extension_installed("vector"));
        let before = registry.clone();
        assert_eq!(
            registry
                .insert(16385, "mood".into(), vec![])
                .unwrap_err()
                .code,
            "42710"
        );
        assert_eq!(
            registry
                .insert(16390, "vector".into(), vec![])
                .unwrap_err()
                .code,
            "42710"
        );
        assert_eq!(registry, before);
        let mut collision = registry.clone();
        collision.definitions.insert(
            16385,
            Definition {
                text_domain: false,
                varchar_domain: false,
                scalar_domain: None,
                row_default: None,
                range_check: None,
                domain_not_null: false,
                container_checks: vec![],
                uuid_check: None,
                int_array_domain: false,
                enum_domain: None,
                order: Vec::new(),
                pending: BTreeSet::new(),
                relation: None,
                array_oid: None,
                range_array_oid: None,
                range_array_override: None,
                companion_array_suffix: None,
                multirange_oid: None,
                companion: None,
                companion_schema: None,
                composite_schema: None,
                label_oids: Vec::new(),
                name: "mood".into(),
                labels: vec![],
                range: None,
            },
        );
        assert!(collision.validate().is_err());
        let mut collision = registry.clone();
        collision.definitions.insert(
            16390,
            Definition {
                text_domain: false,
                varchar_domain: false,
                scalar_domain: None,
                row_default: None,
                range_check: None,
                domain_not_null: false,
                container_checks: vec![],
                uuid_check: None,
                int_array_domain: false,
                enum_domain: None,
                order: Vec::new(),
                pending: BTreeSet::new(),
                relation: None,
                array_oid: None,
                range_array_oid: None,
                range_array_override: None,
                companion_array_suffix: None,
                multirange_oid: None,
                companion: None,
                companion_schema: None,
                composite_schema: None,
                label_oids: Vec::new(),
                name: "vector".into(),
                labels: vec![],
                range: None,
            },
        );
        assert!(collision.validate().is_err());
        registry.unaccent =
            Some(super::super::extensions::UnaccentInstallation::new(&[16388, 16389]).unwrap());
        assert!(registry.validate().is_err());
        assert!(
            serde_json::from_str::<Registry>(r#"{"definitions":{},"vector":"unrecognized"}"#)
                .is_err()
        );
    }

    fn registry() -> Registry {
        let mut registry = Registry::default();
        registry
            .insert(
                16384,
                "mood".into(),
                vec!["z".into(), "a".into(), "".into()],
            )
            .unwrap();
        registry
    }
    #[test]
    fn values_use_declaration_order_and_exact_identity() {
        let mut registry = registry();
        assert!(input("z", 16384, &registry).unwrap() < input("a", 16384, &registry).unwrap());
        assert_eq!(input("Z", 16384, &registry).unwrap_err().code, "22P02");
        assert_eq!(input("z ", 16384, &registry).unwrap_err().code, "22P02");
        registry
            .insert(16385, "other".into(), vec!["z".into()])
            .unwrap();
        assert_ne!(
            input("z", 16384, &registry).unwrap(),
            input("z", 16385, &registry).unwrap()
        );
        assert_eq!(registry.resolve(Some("public"), "mood"), Some(16384));
        assert_eq!(registry.resolve(Some("pg_catalog"), "mood"), None);
        let mut value = input("z", 16384, &registry).unwrap();
        value.ordinal = 1;
        assert!(!valid_value(&value, &registry));
        value.ordinal = 0;
        value.label = "a".into();
        assert!(!valid_value(&value, &registry));
    }
    #[test]
    fn registry_validation_and_insertion_are_atomic() {
        let mut registry = registry();
        registry.vector = super::super::vector_catalog::State::LegacyBootstrap;
        let before = registry.clone();
        assert_eq!(
            registry
                .insert(16385, "halfvec".into(), vec!["x".into()])
                .unwrap_err()
                .code,
            "42710"
        );
        assert_eq!(registry, before);
        let mut invalid = registry.clone();
        invalid.definitions.get_mut(&16384).unwrap().name = "halfvec".into();
        assert_eq!(invalid.validate().unwrap_err().code, "54000");
        assert_eq!(
            registry
                .insert(16385, "new".into(), vec!["x".into(), "x".into()])
                .unwrap_err()
                .code,
            "23505"
        );
        assert_eq!(registry, before);
        assert_eq!(
            registry
                .insert(16385, "new".into(), vec!["a".repeat(64)])
                .unwrap_err()
                .code,
            "42602"
        );
        assert_eq!(registry, before);
        registry.insert(16385, "empty".into(), vec![]).unwrap();
        registry.validate().unwrap();
        let stored = serde_json::to_string(&registry).unwrap();
        let restored: Registry = serde_json::from_str(&stored).unwrap();
        assert_eq!(registry, restored);
        registry
            .definitions
            .get_mut(&16384)
            .unwrap()
            .labels
            .push("z".into());
        assert!(registry.validate().is_err());
    }
    #[test]
    fn labels_are_byte_bounded_and_persisted_values_require_membership() {
        let mut registry = Registry::default();
        registry
            .insert(16384, "utf8".into(), vec!["猫".repeat(21)])
            .unwrap();
        assert!(
            registry
                .insert(16385, "too_long".into(), vec!["猫".repeat(22)])
                .is_err()
        );
        let value = input(&"猫".repeat(21), 16384, &registry).unwrap();
        let stored = serde_json::to_string(&value).unwrap();
        let restored: EnumValue = serde_json::from_str(&stored).unwrap();
        assert!(valid_value(&restored, &registry));
        assert!(
            serde_json::from_str::<EnumValue>(
                "{\"oid\":16384,\"ordinal\":0,\"label\":\"x\",\"extra\":1}"
            )
            .is_err()
        );
        assert!(registry.bytes() >= value.bytes());
        assert_eq!(
            validate_cast(Type::Enum(16384), Type::Enum(16385))
                .unwrap_err()
                .code,
            "42846"
        );
    }
}
