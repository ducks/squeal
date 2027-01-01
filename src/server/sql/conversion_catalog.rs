//! Pinned default character conversions and C procedure metadata.
use super::{
    Type, Value, discovery, encoding,
    types::{Result, SqlError},
};
mod data;

struct Conversion(i64, &'static str, i64, i64, u32);
struct Procedure(u32, &'static str, &'static str);

pub(super) const FIELDS: &[(&str, Type)] = &[
    ("oid", Type::Oid),
    ("conname", Type::Name),
    ("connamespace", Type::Oid),
    ("conowner", Type::Oid),
    ("conforencoding", Type::Int4),
    ("contoencoding", Type::Int4),
    ("conproc", Type::Regproc),
    ("condefault", Type::Bool),
];

pub(super) fn rows() -> Vec<Vec<Value>> {
    data::ROWS
        .iter()
        .map(|&Conversion(oid, name, src, dst, proc)| {
            vec![
                Value::Integer(oid),
                Value::Text(name.into()),
                Value::Integer(11),
                Value::Integer(10),
                Value::Integer(src),
                Value::Integer(dst),
                Value::Procedure(proc),
                Value::Bool(true),
            ]
        })
        .collect()
}

pub(super) fn procedures() -> impl Iterator<Item = Vec<Value>> {
    data::PROCEDURES.iter().map(|&Procedure(oid, name, _)| {
        vec![
            Value::Integer(oid.into()),
            Value::Text(name.into()),
            Value::Integer(11),
            Value::Integer(23),
            Value::Integer(6),
            Value::Text(name.into()),
            Value::Byte(b'i'),
            Value::Bool(true),
            Value::Bool(false),
            Value::Byte(b's'),
            Value::Byte(b'f'),
            Value::Bool(false),
            Value::Bool(false),
            Value::Scalar(discovery::Kind::OidVector, "23 23 2275 2281 23 16".into()),
            Value::Integer(13),
            Value::Integer(0),
        ]
    })
}

pub(super) fn procedure(oid: u32) -> Option<(&'static str, &'static str)> {
    let i = data::PROCEDURES.binary_search_by_key(&oid, |p| p.0).ok()?;
    let p = &data::PROCEDURES[i];
    Some((p.1, p.2))
}

pub(super) fn lookup(name: &str) -> Option<u32> {
    data::PROCEDURES
        .iter()
        .find_map(|p| (p.1 == name).then_some(p.0))
}

pub(super) fn encoding(id: i64) -> &'static str {
    data::ENCODINGS.get(id as usize).copied().unwrap_or("")
}

fn id(name: &str, role: &str) -> Result<i64> {
    let normalize = |s: &str| {
        s.bytes()
            .filter(u8::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase() as char)
            .collect::<String>()
    };
    let key = normalize(name);
    match key.as_str() {
        "unicode" => Ok(6),
        "iso88591" => Ok(8),
        _ => data::ENCODINGS
            .iter()
            .position(|s| normalize(s) == key)
            .map(|n| n as i64)
            .ok_or_else(|| {
                SqlError::new("22023", format!("invalid {role} encoding name \"{name}\""))
            }),
    }
}

pub(super) fn builtin(name: &str) -> bool {
    data::ROWS.iter().any(|row| row.1 == name)
}

pub(super) fn supports(source: i64, destination: i64, function: u32) -> bool {
    data::ROWS
        .iter()
        .any(|row| row.2 == source && row.3 == destination && row.4 == function)
}

pub(super) fn check_pair(source: i64, destination: i64, procedure: u32) -> Result<()> {
    if supports(source, destination, procedure) {
        return Ok(());
    }
    let mut rows = data::ROWS.iter().filter(|row| row.4 == procedure);
    if let Some(first) = rows.next() {
        let (label, expected, got) = if rows.clone().all(|r| r.2 == first.2) && source != first.2 {
            ("source", first.2, source)
        } else if rows.all(|r| r.3 == first.3) && destination != first.3 {
            ("destination", first.3, destination)
        } else {
            return Err(SqlError::new(
                "XX000",
                "conversion function does not support the encoding pair",
            ));
        };
        return Err(SqlError::new(
            "XX000",
            format!(
                "expected {label} encoding \"{}\", but got \"{}\"",
                encoding(expected),
                encoding(got)
            ),
        ));
    }
    Err(SqlError::new(
        "42883",
        "unknown encoding conversion function",
    ))
}

pub(super) fn ddl_encoding(name: &str, role: &str) -> Result<i64> {
    id(name, role).map_err(|_| {
        SqlError::new(
            "42704",
            format!("{role} encoding \"{name}\" does not exist"),
        )
    })
}

pub(super) fn convert(bytes: &[u8], source: &str, destination: &str) -> Result<Vec<u8>> {
    let src = id(source, "source")?;
    let dst = id(destination, "destination")?;
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if src != dst && src != 0 && dst != 0 && !data::ROWS.iter().any(|c| c.2 == src && c.3 == dst) {
        return Err(SqlError::new(
            "42883",
            format!(
                "default conversion function for encoding \"{}\" to \"{}\" does not exist",
                encoding(src),
                encoding(dst)
            ),
        ));
    }
    // Every registered encoding shares the nonzero ASCII repertoire.
    if bytes.is_ascii() && !bytes.contains(&0) {
        return Ok(bytes.to_vec());
    }
    let text = encoding::convert(bytes, encoding(src))?;
    if src == dst || dst == 0 {
        return Ok(bytes.to_vec());
    }
    encoding::encode(&text, encoding(dst))
}
