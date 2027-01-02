//! PostgreSQL 18.7 compatibility descriptors. Catalog lookup does not
//! authorize an SQL call or expand the executable routine inventory.
use super::{Type, Value, base, discovery, enums};
mod data;

pub(super) const ACCESS_METHODS: &[(u32, &str, u32, u8)] = data::METHODS;

#[derive(Clone, Copy)]
pub(super) struct CatalogType {
    pub oid: u32,
    pub name: &'static str,
    pub kind: u8,
    pub input: u32,
    pub element: u32,
    pub array: u32,
    pub relation: u32,
    pub collation: u32,
    pub length: i16,
}

// Catalog-only identities are available to regtype and discovery. They
// are intentionally separate from the set of executable SQL codecs.
pub(super) fn supplemental() -> &'static [CatalogType] {
    static TYPES: std::sync::OnceLock<Vec<CatalogType>> = std::sync::OnceLock::new();
    TYPES.get_or_init(|| {
        let mut known = super::functions::input_functions()
            .map(|(ty, _)| ty.oid() as u32)
            .collect::<std::collections::BTreeSet<_>>();
        let mut extra = Vec::new();
        for ty in data::SPECIAL.iter().filter(|t| t.element == 0) {
            if known.insert(ty.oid) {
                extra.push(*ty);
            }
        }
        for ty in data::SPECIAL.iter().filter(|t| t.element != 0) {
            if known.contains(&ty.element) && !known.contains(&ty.oid) {
                extra.push(*ty);
            }
        }
        extra
    })
}

pub(super) fn identity(oid: u32) -> Option<&'static CatalogType> {
    supplemental().iter().find(|t| t.oid == oid)
}

pub(super) fn array_oid(element: u32) -> u32 {
    supplemental()
        .iter()
        .find(|t| t.element == element)
        .map_or(0, |t| t.oid)
}

pub(super) fn row_type(relation: u32) -> u32 {
    supplemental()
        .iter()
        .find(|t| t.kind == b'c' && t.relation == relation)
        .map_or(0, |t| t.oid)
}

// Pass by value, alignment, storage, and the procedure OIDs in FIELDS order.
#[derive(Clone, Copy)]
struct Layout(bool, u8, u8, [u32; 7]);

pub(super) const FIELDS: [(&str, Type); 12] = [
    ("typisdefined", Type::Bool),
    ("typbyval", Type::Bool),
    ("typalign", Type::Char),
    ("typstorage", Type::Char),
    ("typsubscript", Type::Regproc),
    ("typoutput", Type::Regproc),
    ("typreceive", Type::Regproc),
    ("typsend", Type::Regproc),
    ("typmodin", Type::Regproc),
    ("typmodout", Type::Regproc),
    ("typanalyze", Type::Regproc),
    ("typdefault", Type::Text),
];

pub(super) fn array_type(oid: u32) -> bool {
    // PostgreSQL type_is_array identifies the array subscript handler.
    data::TYPES
        .binary_search_by_key(&oid, |row| row.0)
        .is_ok_and(|i| data::TYPES[i].1.3[0] == 6179)
}

fn builtin(oid: u32) -> Layout {
    let index = data::TYPES
        .binary_search_by_key(&oid, |row| row.0)
        .expect("registered type layout");
    data::TYPES[index].1
}

impl Layout {
    fn append(self, row: &mut Vec<Value>, defined: bool) {
        row.extend([
            Value::Bool(defined),
            Value::Bool(self.0),
            Value::Byte(self.1),
            Value::Byte(self.2),
        ]);
        row.extend(self.3.map(Value::Procedure));
        row.push(Value::Null);
    }
}

pub(super) fn append_builtin(row: &mut Vec<Value>, oid: u32) {
    builtin(oid).append(row, true);
}

fn double_aligned(def: crate::sql::ranges::Definition) -> bool {
    match def.subtype() {
        Type::Composite(_) => true,
        Type::Domain(_) => false, // Only integer domains have a range codec.
        ty => builtin(ty.oid() as u32).1 == b'd',
    }
}

pub(super) fn append_array(row: &mut Vec<Value>, registry: &enums::Registry, element: u32) {
    let def = &registry.definitions[&element];
    let double = registry.base.composites.contains_key(&element)
        || matches!(def.scalar_domain, Some(Type::Composite(_)))
        || def.range.is_some_and(double_aligned)
        || matches!(registry.base.types.get(&element), Some(Some(d)) if d.layout == base::Layout::Int8);
    // PostgreSQL arrays use integer alignment unless their element needs double alignment.
    builtin(if double { 1016 } else { 1007 }).append(row, true);
}

const ENUM: Layout = Layout(true, b'i', b'p', [0, 3507, 3532, 3533, 0, 0, 0]);

pub(super) fn append_user(row: &mut Vec<Value>, registry: &enums::Registry, oid: u32, kind: u8) {
    let layout = match kind {
        b'c' => builtin(2249),
        b'e' => ENUM,
        b'r' | b'm' => {
            let range = if kind == b'r' { oid } else { oid - 1 };
            let mut meta = builtin(if kind == b'r' { 3904 } else { 4451 });
            if registry
                .definitions
                .get(&range)
                .and_then(|d| d.range)
                .is_some_and(double_aligned)
            {
                meta.1 = b'd';
            }
            meta
        }
        b'd' => {
            let mut meta = match registry.domain(oid).expect("registered domain").base() {
                Type::Enum(_) => ENUM,
                Type::Composite(_) => builtin(2249),
                ty => builtin(ty.oid() as u32),
            };
            meta.3[2] = 2598; // domain_recv
            meta.3[4] = 0;
            meta.3[5] = 0;
            meta
        }
        _ => match registry.base.types.get(&oid) {
            Some(None) => {
                return Layout(true, b'i', b'p', [0, 2399, 0, 0, 0, 0, 0]).append(row, false);
            }
            Some(Some(def)) => {
                if def.layout == base::Layout::Widget {
                    return Layout(false, b'd', b'p', [0, def.output, 0, 0, 2917, 2918, 0])
                        .append(row, true);
                }
                let mut meta = builtin(match def.layout {
                    base::Layout::Widget => unreachable!(),
                    base::Layout::Text | base::Layout::VariableBool => 25,
                    base::Layout::Int4 => 23,
                    base::Layout::Int8 => 20,
                });
                // A variable-length base type defaults to plain storage.
                meta.2 = b'p';
                meta.3 = [0, def.output, 0, 0, 0, 0, 0];
                meta
            }
            None => {
                let mut meta = Layout(false, b'i', b'x', [0; 7]);
                if let Some(hstore) = registry.hstore.as_ref().filter(|h| h.type_oid == oid) {
                    meta.3[1] = hstore.functions["hstore_out"];
                    meta.3[3] = hstore.functions["hstore_send"];
                }
                meta
            }
        },
    };
    layout.append(row, true);
    if let Some(text) = registry.base.default_literal(Type::Base(oid)) {
        *row.last_mut().unwrap() = Value::Text(text.to_owned());
    }
}

// OID, name, result, implementation, volatility, strict, parallel, leakproof, arguments.
struct Routine(
    u32,
    &'static str,
    u32,
    &'static str,
    u8,
    bool,
    u8,
    bool,
    &'static str,
);

pub(super) fn name(oid: u32) -> Option<&'static str> {
    data::ROUTINES
        .binary_search_by_key(&oid, |p| p.0)
        .ok()
        .map(|i| data::ROUTINES[i].1)
}

pub(super) fn raw_signatures() -> impl Iterator<Item = (u32, &'static str, &'static str)> {
    data::ROUTINES.iter().map(|p| (p.0, p.1, p.8))
}

pub(super) fn argument_ids(args: &str) -> impl Iterator<Item = u32> {
    args.split_ascii_whitespace()
        .map(|oid| oid.parse().expect("catalog argument OID"))
}

pub(super) fn signatures() -> impl Iterator<Item = (u32, &'static str, impl Iterator<Item = u32>)> {
    raw_signatures().map(|(id, name, args)| (id, name, argument_ids(args)))
}

pub(super) fn lookup(name: &str) -> Option<u32> {
    data::ROUTINES
        .iter()
        .find_map(|p| (p.1 == name).then_some(p.0))
}

pub(super) fn rows() -> impl Iterator<Item = Vec<Value>> {
    data::ROUTINES.iter().map(
        |&Routine(oid, name, result, src, volatility, strict, parallel, leak, args)| {
            vec![
                Value::Integer(oid.into()),
                Value::Text(name.into()),
                Value::Integer(11),
                Value::Integer(result.into()),
                Value::Integer(args.split_ascii_whitespace().count() as i64),
                Value::Text(src.into()),
                Value::Byte(volatility),
                Value::Bool(strict),
                Value::Bool(false),
                Value::Byte(parallel),
                Value::Byte(b'f'),
                Value::Bool(false),
                Value::Bool(leak),
                Value::Scalar(discovery::Kind::OidVector, args.into()),
            ]
        },
    )
}

pub(super) fn overloaded(name: &str) -> bool {
    data::OVERLOADED.contains(&name)
}

pub(super) fn planner_support(oid: u32) -> u32 {
    data::SUPPORT
        .iter()
        .find_map(|&(id, support)| (id == oid).then_some(support))
        .unwrap_or(0)
}
