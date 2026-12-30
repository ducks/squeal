//! PostgreSQL aggregate metadata. Descriptors do not enable calls to
//! transition functions or change which aggregates the executor supports.
use super::{Type, Value, discovery};
mod data;
pub(super) use data::FIELDS;

// Catalog order, with transition function links and state fields grouped.
struct Aggregate(
    u32,
    u8,
    i64,
    [u32; 8],
    bool,
    bool,
    u8,
    u8,
    [i64; 5],
    Option<&'static str>,
    Option<&'static str>,
);

pub(super) fn rows() -> Vec<Vec<Value>> {
    let text = |s: Option<&str>| s.map_or(Value::Null, |s| Value::Text(s.into()));
    data::AGGREGATES
        .iter()
        .map(
            |&Aggregate(
                oid,
                kind,
                direct,
                functions,
                extra,
                mextra,
                modify,
                mmodify,
                state,
                init,
                minit,
            )| {
                let mut row = vec![
                    Value::Procedure(oid),
                    Value::Byte(kind),
                    Value::Integer(direct),
                ];
                row.extend(functions.map(Value::Procedure));
                row.extend([
                    Value::Bool(extra),
                    Value::Bool(mextra),
                    Value::Byte(modify),
                    Value::Byte(mmodify),
                ]);
                row.extend(state.map(Value::Integer));
                row.extend([text(init), text(minit)]);
                row
            },
        )
        .collect()
}

// OID, SQL name, result, source, volatility, strictness, parallelism,
// kind, leakproofness, argument vector and regproc name ambiguity.
struct Procedure(
    u32,
    &'static str,
    u32,
    &'static str,
    u8,
    bool,
    u8,
    u8,
    bool,
    &'static str,
    bool,
);

pub(super) fn procedures() -> impl Iterator<Item = Vec<Value>> {
    data::PROCEDURES.iter().map(
        |&Procedure(oid, name, result, src, vol, strict, parallel, kind, leak, args, _)| {
            vec![
                Value::Integer(oid.into()),
                Value::Text(name.into()),
                Value::Integer(11),
                Value::Integer(result.into()),
                Value::Integer(args.split_ascii_whitespace().count() as i64),
                Value::Text(src.into()),
                Value::Byte(vol),
                Value::Bool(strict),
                Value::Bool(false),
                Value::Byte(parallel),
                Value::Byte(kind),
                Value::Bool(false),
                Value::Bool(leak),
                Value::Scalar(discovery::Kind::OidVector, args.into()),
                Value::Integer(12),
                Value::Integer(0),
            ]
        },
    )
}

pub(super) fn name(oid: u32) -> Option<(&'static str, bool)> {
    data::PROCEDURES
        .binary_search_by_key(&oid, |p| p.0)
        .ok()
        .map(|i| {
            let p = &data::PROCEDURES[i];
            (p.1, p.10)
        })
}

pub(super) fn lookup(name: &str) -> Option<(u32, bool)> {
    data::PROCEDURES
        .iter()
        .find_map(|p| (p.1 == name).then_some((p.0, p.10)))
}

/// Look up a transition or final function by its complete signature.
pub(super) fn support(name: &str, args: &[Type]) -> Option<(u32, bool)> {
    let vector = args
        .iter()
        .map(|ty| ty.oid().to_string())
        .collect::<Vec<_>>()
        .join(" ");
    data::PROCEDURES
        .iter()
        .find(|p| p.1 == name && p.7 == b'f' && p.9 == vector)
        .map(|p| (p.2, p.5))
}
