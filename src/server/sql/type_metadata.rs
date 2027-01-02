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

pub(super) const FIELDS: [(&str, Type); 15] = [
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
    ("typcategory", Type::Char),
    ("typispreferred", Type::Bool),
    ("typdefaultbin", Type::PgNodeTree),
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
    let (category, preferred) = preference(oid);
    row.extend([Value::Byte(category), Value::Bool(preferred), Value::Null]);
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
    let mut meta = builtin(if double { 1016 } else { 1007 });
    if let Some(Some(def)) = registry.base.types.get(&element) {
        meta.3[4] = if def.support.varchar_mod_in { 2915 } else { 0 };
        meta.3[5] = if def.support.varchar_mod_out { 2916 } else { 0 };
    }
    meta.append(row, true);
    row.extend([Value::Byte(b'A'), Value::Bool(false), Value::Null]);
}

const ENUM: Layout = Layout(true, b'i', b'p', [0, 3507, 3532, 3533, 0, 0, 0]);

// Categories and preferences from PostgreSQL 18.7 pg_type.dat.
fn preference(oid: u32) -> (u8, bool) {
    match oid {
        1000 | 1001 | 1002 | 1003 | 1016 | 1005 | 22 | 1006 | 1007 | 1008 | 1009 | 1028 | 1010
        | 1011 | 1012 | 30 | 1013 | 210 | 270 | 272 | 273 | 199 | 143 | 271 | 1017 | 1018
        | 1019 | 1020 | 1027 | 629 | 1021 | 1022 | 719 | 791 | 1040 | 1041 | 651 | 775 | 1034
        | 1014 | 1015 | 1182 | 1183 | 1115 | 1185 | 1187 | 1270 | 1561 | 1563 | 1231 | 2201
        | 2207 | 2208 | 2209 | 2210 | 4192 | 2211 | 4097 | 4090 | 2951 | 3221 | 3643 | 3644
        | 3645 | 3735 | 3770 | 3807 | 4073 | 2949 | 5039 | 3905 | 3907 | 3909 | 3911 | 3913
        | 3927 | 6150 | 6151 | 6152 | 6153 | 6155 | 6157 | 1263 => (b'A', false),
        16 => (b'B', true),
        71 | 75 | 81 | 83 => (b'C', false),
        1082 | 1083 | 1114 | 1266 => (b'D', false),
        1184 => (b'D', true),
        600 | 601 | 602 | 603 | 604 | 718 => (b'G', false),
        650 => (b'I', false),
        869 => (b'I', true),
        20 | 21 | 23 | 24 | 700 | 790 | 1700 | 2202 | 2203 | 2204 | 2205 | 4191 | 2206 | 4096
        | 4089 | 3734 | 3769 => (b'N', false),
        26 | 701 => (b'N', true),
        32 | 2249 | 2287 | 2275 | 2276 | 2277 | 2278 | 2279 | 3838 | 2280 | 2281 | 2283 | 2776
        | 3500 | 3115 | 325 | 3310 | 269 | 3831 | 5077 | 5078 | 5079 | 5080 | 4537 | 4538 => {
            (b'P', false)
        }
        3904 | 3906 | 3908 | 3910 | 3912 | 3926 | 4451 | 4532 | 4533 | 4534 | 4535 | 4536 => {
            (b'R', false)
        }
        19 | 1042 | 1043 => (b'S', false),
        25 => (b'S', true),
        1186 => (b'T', true),
        1560 => (b'V', false),
        1562 => (b'V', true),
        705 => (b'X', false),
        18 | 194 | 3361 | 3402 | 5017 | 4600 | 4601 => (b'Z', false),
        _ => (b'U', false),
    }
}

pub(super) fn append_user(row: &mut Vec<Value>, registry: &enums::Registry, oid: u32, kind: u8) {
    append_user_layout(row, registry, oid, kind);
    let (category, preferred) = match kind {
        b'c' => (b'C', false),
        b'e' => (b'E', false),
        b'r' | b'm' => (b'R', false),
        b'd' => (
            preference(registry.domain(oid).unwrap().base().oid() as u32).0,
            false,
        ),
        _ => registry
            .base
            .types
            .get(&oid)
            .and_then(|d| d.as_ref()?.preference)
            .map_or((b'U', false), |p| (p.category, p.preferred)),
    };
    let mut expression = Value::Null;
    if let Some(domain) = registry.definitions.get(&oid)
        && let Some(default) = &domain.row_default
        && let Some(Type::Composite(id)) = domain.scalar_domain
        && let Some(base) = registry.definitions.get(&id)
    {
        expression = Value::Text(default.expression(&base.name));
        *row.last_mut().unwrap() = expression.clone();
    }
    row.extend([Value::Byte(category), Value::Bool(preferred), expression]);
}

fn support_functions(def: &base::Definition) -> [u32; 7] {
    let support = def.support;
    [
        if support.raw_subscript { 6180 } else { 0 },
        def.output,
        support.receive.unwrap_or(0),
        support.send.unwrap_or(0),
        if support.varchar_mod_in { 2915 } else { 0 },
        if support.varchar_mod_out { 2916 } else { 0 },
        if support.ts_analyze { 3688 } else { 0 },
    ]
}
fn append_user_layout(row: &mut Vec<Value>, registry: &enums::Registry, oid: u32, kind: u8) {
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
                Type::Base(id) => {
                    let def = registry.base.types[&id]
                        .as_ref()
                        .expect("validated domain base");
                    let mut functions = support_functions(def);
                    functions[0] = 0;
                    Layout(false, b'i', def.storage.unwrap_or(b'p'), functions)
                }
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
                if def.layout == base::Layout::Int44 {
                    return Layout(false, b'i', b'p', [6180, def.output, 0, 0, 0, 0, 0])
                        .append(row, true);
                }
                if def.layout == base::Layout::Widget {
                    return Layout(false, b'd', b'p', [0, def.output, 0, 0, 2917, 2918, 0])
                        .append(row, true);
                }
                let mut meta = builtin(match def.layout {
                    base::Layout::Widget | base::Layout::Int44 => unreachable!(),
                    base::Layout::Varchar => 1043,
                    base::Layout::Text | base::Layout::VariableBool => 25,
                    base::Layout::Int4 => 23,
                    base::Layout::Int8 => 20,
                });
                // A variable-length base type defaults to plain storage.
                meta.2 = def.storage.unwrap_or(b'p');
                meta.3 = support_functions(def);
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
