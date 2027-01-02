use super::*;
use crate::sql::{
    array::{Array, Dimension, Element},
    routines::Signature,
};

fn array(element: Element, values: Vec<Value>) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    Value::Array(Box::new(Array {
        element,
        dimensions: vec![Dimension {
            lower: 1,
            length: values.len(),
        }],
        values,
    }))
}

// Builtin signatures with named or OUT parameters in the pinned inventory.
fn builtin_args(oid: u32) -> (&'static [i64], &'static [u8], &'static [&'static str]) {
    match oid {
        3971 | 3987 => (&[2281, 2276], b"iv", &[]),
        3217 | 3940 => (&[3802, 1009], b"iv", &["from_json", "path_elems"]),
        3951 | 3953 => (&[114, 1009], b"iv", &["from_json", "path_elems"]),
        6212 => (&[], b"", &["mean", "stddev"]),
        6339..=6341 => (&[], b"", &["min", "max"]),
        3538 => (&[], b"", &["value", "delimiter"]),
        6211 => (
            &[25; 6],
            b"iioooo",
            &[
                "value",
                "type_name",
                "message",
                "detail",
                "hint",
                "sql_error_code",
            ],
        ),
        3423 => (
            &[2205, 2205, 2205, 16, 23],
            b"ioooo",
            &["rootrelid", "relid", "parentrelid", "isleaf", "level"],
        ),
        3425 => (&[2205, 2205], b"io", &["partitionid", "relid"]),
        _ => (&[], b"", &[]),
    }
}

fn user_args(sig: &Signature) -> [Value; 3] {
    let args = sig.declared_args();
    let names = if args.iter().any(|a| !a.0.is_empty()) {
        array(
            Element::Text,
            args.iter().map(|a| Value::Text(a.0.into())).collect(),
        )
    } else {
        Value::Null
    };
    if sig.outputs.is_empty() && !sig.variadic {
        return [Value::Null, Value::Null, names];
    }
    [
        array(
            Element::Oid,
            args.iter()
                .map(|a| Value::Integer(a.1.oid().into()))
                .collect(),
        ),
        array(
            Element::Char,
            args.iter().map(|a| Value::Byte(a.2)).collect(),
        ),
        names,
    ]
}

pub(super) fn extend(catalog: &Catalog, row: &mut Vec<Value>) {
    let Value::Integer(id) = row[0] else {
        unreachable!()
    };
    let oid = id as u32;
    let definition = catalog.routines.definitions.get(&oid);
    let sig = definition.and_then(|d| d.sql.as_ref());
    if let Some(element) = sig.and_then(Signature::variadic_element) {
        row[15] = Value::Integer(element.oid().into());
    } else if matches!(oid, 3217 | 3940 | 3951 | 3953) {
        row[15] = Value::Integer(25);
    }
    let library = sig
        .and_then(|s| s.module.as_deref())
        .or_else(|| crate::sql::conversion_catalog::procedure(oid).map(|(_, library)| library))
        .or_else(|| match &row[1] {
            Value::Text(name) if row[14] == Value::Integer(C_LANGUAGE) => match name.as_str() {
                "hstore_in" => Some("$libdir/hstore"),
                "vector_in" | "halfvec_in" => Some("$libdir/vector"),
                _ => None,
            },
            _ => None,
        });
    // As in pg_attrdef, represent a parsed expression by its SQL source.
    let body = match oid {
        879 => Value::Text("SELECT lpad($1, $2, ' ')".into()),
        880 => Value::Text("SELECT rpad($1, $2, ' ')".into()),
        _ => definition
            .filter(|_| sig.is_some_and(|s| s.return_body || s.atomic_targets.is_some()))
            .map_or(Value::Null, |d| Value::Text(d.body.clone())),
    };
    // Like function bodies, parsed defaults are represented by SQL source.
    row.extend([
        Value::Integer(if oid == 6212 {
            2
        } else {
            sig.map_or(0, |s| (s.defaults.len() + s.literals.len()) as i64)
        }),
        if let Some(sig) = sig.filter(|s| !s.literals.is_empty()) {
            Value::Text(
                sig.literals
                    .iter()
                    .map(|s| format!("'{}'", s.replace('\'', "''")))
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        } else if let Some(sig) = sig.filter(|s| !s.defaults.is_empty()) {
            Value::Text(
                sig.defaults
                    .iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        } else if oid == 6212 {
            Value::Text("0, 1".into())
        } else {
            Value::Null
        },
        library.map_or(Value::Null, |s| Value::Text(s.into())),
        body,
    ]);
    row.extend(sig.map_or_else(
        || {
            let (types, modes, names) = builtin_args(oid);
            [
                array(
                    Element::Oid,
                    types.iter().copied().map(Value::Integer).collect(),
                ),
                array(
                    Element::Char,
                    modes.iter().copied().map(Value::Byte).collect(),
                ),
                array(
                    Element::Text,
                    names.iter().map(|&n| Value::Text(n.into())).collect(),
                ),
            ]
        },
        user_args,
    ));
    // pg_proc.dat supplies builtin defaults of 1 and 0. CREATE FUNCTION
    // uses a language-dependent default cost and estimates 1000 set rows.
    let cost = match oid {
        2079..=2081 => 10.0,
        _ if definition.is_some()
            && !matches!(row[14], Value::Integer(INTERNAL_LANGUAGE | C_LANGUAGE)) =>
        {
            100.0
        }
        _ => 1.0,
    };
    let rows = match oid {
        3425 => 10.0,
        _ if row[11] == Value::Bool(true) => 1000.0,
        _ => 0.0,
    };
    let support = match oid {
        2147 | 2803 => 6236, // count
        6179 => 6380,        // array_subscript_handler
        _ => crate::sql::type_metadata::planner_support(oid),
    };
    row.extend([
        Value::Integer(catalog.namespaces.acls.owner_id(oid).into()),
        Value::Float4(crate::sql::float4::Float4::new(cost)),
        Value::Float4(crate::sql::float4::Float4::new(rows)),
        Value::Procedure(support),
    ]);
}
