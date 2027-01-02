// Rust implementations of selected PostgreSQL regression extension exports.
// Only the operator-supplied file is inspected. Never dlopen it.
mod atomic;
mod wide;
use super::{routines::Signature, types::*};
use std::{collections::BTreeSet, path::Path, sync::OnceLock};

struct Module {
    path: String,
    exports: BTreeSet<String>,
}

static MODULE: OnceLock<Module> = OnceLock::new();

pub(super) fn configured() -> bool {
    MODULE.get().is_some()
}

pub(crate) fn configure(path: String) -> anyhow::Result<()> {
    let file = Path::new(&path);
    anyhow::ensure!(
        file.is_absolute() && file.is_file() && file.metadata()?.len() <= 16 << 20,
        "expected absolute regression library path"
    );
    let bytes = std::fs::read(file)?;
    let exports: BTreeSet<_> = bytes
        .split(|b| *b == 0)
        .filter_map(|name| name.strip_prefix(b"pg_finfo_"))
        .filter_map(|s| std::str::from_utf8(s).ok())
        .map(str::to_owned)
        .collect();
    anyhow::ensure!(
        exports.contains("binary_coercible") && exports.contains("expanded_record_identity"),
        "missing regression module exports"
    );
    anyhow::ensure!(
        MODULE.set(Module { path, exports }).is_ok(),
        "duplicate regression module"
    );
    Ok(())
}

fn lookup(path: &str) -> Result<&'static Module> {
    let module = MODULE.get().ok_or_else(|| {
        SqlError::new(
            "0A000",
            "LANGUAGE C requires PostgreSQL binary module support",
        )
    })?;
    if path != module.path {
        return Err(SqlError::new(
            "58P01",
            format!("could not access file \"{path}\": No such file or directory"),
        ));
    }
    Ok(module)
}

pub(super) fn load(path: &str) -> Result<()> {
    // Like repeated LOAD of a preloaded library, resolve the existing mapping.
    lookup(path).map(|_| ())
}

pub(super) fn validate(path: &str, symbol: &str, sig: &Signature) -> Result<()> {
    let module = lookup(path)?;
    if !module.exports.contains(symbol) {
        return Err(SqlError::new(
            "42883",
            format!("could not find function \"{symbol}\" in file \"{path}\""),
        ));
    }
    use Type::*;
    if !sig.strict && !sig.args.is_empty()
        || sig.return_body
        || !matches!(sig.volatility, b'i' | b's' | b'v')
        || !matches!(sig.parallel, b'r' | b's' | b'u')
        || !matches!(
            (symbol, sig.types().as_slice(), sig.result),
            ("widget_in" | "int44in", [Cstring], Base(_))
                | ("widget_out" | "int44out", [Base(_)], Cstring)
                | ("test_atomic_ops", [], Bool)
                | (
                    "pt_in_widget",
                    [Scalar(super::discovery::Kind::Point), Base(_)],
                    Bool
                )
                | ("reverse_name", [Name], Name)
                | ("overpaid", [Composite(_)], Bool)
                | ("is_catalog_text_unique_index_oid", [Oid], Bool)
                | ("binary_coercible", [Oid, Oid], Bool)
                | ("make_tuple_indirect", [Record], Record)
                | ("test_valid_server_encoding", [Text], Bool)
                | (
                    "test_text_to_wchars",
                    [Text, Text],
                    Array(super::array::Element::Int4)
                )
                | (
                    "test_wchars_to_text",
                    [Text, Array(super::array::Element::Int4)],
                    Text
                )
                | ("test_bytea_to_text", [Bytea], Text)
                | ("test_text_to_bytea", [Text], Bytea)
                | ("test_mblen_func", [Text, Text, Text, Int4], Int4)
                | ("test_pglz_compress", [Bytea], Bytea)
                | ("test_pglz_decompress", [Bytea, Int4, Bool], Bytea)
                | ("expanded_record_identity", [AnyElement], AnyElement)
                | ("expanded_record_info", [AnyElement], Text)
                | ("expanded_record_field_text", [AnyElement, Int4], Text)
        )
    {
        return Err(SqlError::new(
            "0A000",
            "unsupported regression module function or signature",
        ));
    }
    Ok(())
}

fn binary_coercible(source: i64, target: i64, context: EvaluationContext) -> Result<bool> {
    if source == target || matches!(target, 2276 | 2283 | 5077) {
        return Ok(true);
    }
    // IsBinaryCoercible accepts range families irrespective of their subtype.
    if matches!(target, 3831 | 5080) {
        return Ok(matches!(source, 3904 | 3906 | 3908 | 3910 | 3912 | 3926)
            || context
                .enums
                .is_some_and(|registry| registry.range(source as u32).is_some()));
    }
    if matches!(target, 4537 | 4538) {
        return Ok(matches!(source, 4451 | 4532..=4536)
            || context
                .enums
                .is_some_and(|registry| registry.multirange(source as u32).is_some()));
    }
    if matches!(target, 2277 | 5078 | 2776 | 5079) {
        let oid = source as u32;
        let base = context
            .enums
            .and_then(|reg| reg.domain(oid))
            .map_or(oid, |domain| domain.base().oid() as u32);
        let array = super::type_metadata::array_type(base)
            || context.enums.is_some_and(|reg| {
                reg.definitions
                    .values()
                    .any(|d| d.array_oid == Some(base) || d.range_array_oid == Some(base))
            });
        return Ok(array == matches!(target, 2277 | 5078));
    }
    if matches!(target, 3500 | 2249 | 2287) {
        return Err(SqlError::new(
            "0A000",
            "unsupported polymorphic coercion target",
        ));
    }
    // Implicit binary casts in pg_cast.dat. Assignment casts are excluded.
    Ok(super::base::BINARY_CASTS
        .iter()
        .any(|&(_, from, to, mode)| {
            mode == b'i' && source == i64::from(from) && target == i64::from(to)
        }))
}

pub(super) fn invoke(
    symbol: &str,
    sig: &Signature,
    values: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    match (symbol, values) {
        (
            "pt_in_widget",
            [
                Value::Scalar(super::discovery::Kind::Point, point),
                Value::Text(widget),
            ],
        ) => {
            let [x, y] = super::geometry::point_coordinates(point)?;
            let [cx, cy, radius] = super::base::widget_coordinates(widget)?;
            let distance = super::geometry::circle::distance([x, y], [cx, cy])?;
            Ok(Value::Bool(distance.get() < radius.get()))
        }
        ("test_atomic_ops", []) => atomic::run(),
        ("overpaid", [Value::Record(record)]) => {
            let [(_, Type::Composite(id))] = sig.args.as_slice() else {
                return Err(SqlError::new("42804", "expected a composite argument"));
            };
            let descriptor = context
                .enums
                .and_then(|r| r.base.composites.get(id))
                .ok_or_else(|| SqlError::new("42704", "unknown table row type"))?;
            let index = descriptor
                .iter()
                .position(|(name, _)| name == "salary")
                .ok_or_else(|| SqlError::new("42703", "attribute \"salary\" does not exist"))?;
            match record.field(index + 1) {
                Some((Type::Int4, Value::Null)) => Ok(Value::Null),
                Some((Type::Int4, Value::Integer(v))) => Ok(Value::Bool(*v > 699)),
                _ => Err(SqlError::new("42804", "expected an integer salary field")),
            }
        }
        ("reverse_name", [Value::Text(value)]) => {
            // The extension iterates the bytes of a NameData value, not
            // Unicode scalars. Never send malformed UTF8 to a text client.
            let reversed = value.bytes().rev().collect();
            String::from_utf8(reversed)
                .map(Value::Text)
                .map_err(|_| SqlError::new("22021", "invalid UTF8 after reversing name bytes"))
        }
        ("test_valid_server_encoding", [Value::Text(name)]) => Ok(wide::valid(name)),
        ("test_text_to_wchars", [Value::Text(name), text]) => wide::to_wide(name, text),
        ("test_wchars_to_text", [Value::Text(name), Value::Array(array)]) => {
            wide::from_wide(name, array)
        }
        ("test_bytea_to_text", [Value::Bytes(b)]) => Ok(super::raw_text::datum(b.clone())),
        ("test_text_to_bytea", [value]) => {
            Ok(Value::Bytes(super::raw_text::bytes(value)?.to_vec()))
        }
        ("test_mblen_func", [Value::Text(f), Value::Text(e), value, Value::Integer(i)]) => {
            super::raw_text::mblen(f, e, value, *i)
        }
        ("test_pglz_compress", [Value::Bytes(b)]) => super::pglz::compress(b),
        (
            "test_pglz_decompress",
            [Value::Bytes(b), Value::Integer(size), Value::Bool(complete)],
        ) => super::pglz::decompress(b, *size, *complete),
        // PostgreSQL 18.7 catalog.c uses a fixed set to avoid catalog access
        // while building the relcache. These are the shared and local
        // security label, replication origin and parameter ACL index OIDs.
        ("is_catalog_text_unique_index_oid", [Value::Integer(oid)]) => {
            Ok(Value::Bool(matches!(*oid, 3593 | 3597 | 6002 | 6246)))
        }
        ("binary_coercible", [Value::Integer(a), Value::Integer(b)]) => {
            Ok(Value::Bool(binary_coercible(*a, *b, context)?))
        }
        ("make_tuple_indirect", [Value::Record(record)]) => record.indirect(context),
        ("expanded_record_identity", [value @ Value::Record(_)]) => Ok(value.clone()),
        ("expanded_record_info", [Value::Record(record)]) => Ok(Value::Text(format!(
            "type record, typmod is default: no, natts {}",
            record.len()
        ))),
        ("expanded_record_field_text", [Value::Record(record), Value::Integer(n)]) => {
            let (_, value) = record
                .field(*n as usize)
                .ok_or_else(|| SqlError::new("XX000", format!("field number {n} out of range")))?;
            Ok(value
                .wire_with_context(context)
                .map_or(Value::Null, Value::Text))
        }
        _ => Err(SqlError::new(
            "0A000",
            "unsupported regression module arguments",
        )),
    }
}
