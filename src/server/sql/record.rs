use super::{
    bind::{self, Bound, Kind},
    types::*,
};
use std::cmp::Ordering;

const MAX_FIELDS: usize = 128;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_DEPTH: usize = 16;

#[derive(Debug, Clone)]
pub struct Record {
    fields: Vec<(Type, Value)>,
    output: String,
    bytes: usize,
    depth: usize,
}

fn field_oid(ty: Type) -> i32 {
    // An untyped string or NULL in a RowExpr retains UNKNOWNOID.
    if ty == Type::Unknown { 705 } else { ty.oid() }
}

pub(super) fn check_width(width: usize) -> Result<()> {
    if width > MAX_FIELDS {
        return Err(SqlError::new("54000", "record field count limit exceeded"));
    }
    Ok(())
}

fn size_error() -> SqlError {
    SqlError::new("54000", "record size limit exceeded")
}

pub(super) fn bind_field(input: Bound, name: &str, position: usize) -> Result<Bound> {
    if input.ty != Type::Record {
        return Err(SqlError::new(
            "42809",
            format!(
                "column notation .{name} applied to type {}, which is not a composite type",
                input.ty.display_name()
            ),
        )
        .at(position));
    }
    let missing = || {
        SqlError::new(
            "42703",
            format!("could not identify column \"{name}\" in record data type"),
        )
        .at(position)
    };
    let Kind::Row(fields) = &input.kind else {
        return Err(missing());
    };
    let index = name
        .strip_prefix('f')
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|i| (1..=fields.len()).contains(i) && format!("f{i}") == name)
        .ok_or_else(missing)?;
    Ok(Bound {
        ty: fields[index - 1].ty,
        label: name.into(),
        kind: Kind::Field(Box::new(input), index),
    })
}

pub(super) fn evaluate(
    fields: &[Bound],
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    check_width(fields.len())?;
    let mut record = Record {
        fields: Vec::with_capacity(fields.len()),
        output: String::from("("),
        bytes: std::mem::size_of::<Record>() + fields.len() * std::mem::size_of::<(Type, Value)>(),
        depth: 1,
    };
    for field in fields {
        let value = bind::evaluate(field, row, parameters, context)?;
        if let Value::Record(inner) = &value {
            record.depth = record.depth.max(inner.depth + 1);
            if record.depth > MAX_DEPTH {
                return Err(SqlError::new("54000", "record nesting limit exceeded"));
            }
        }
        record.bytes = record.bytes.saturating_add(value.bytes());
        if record.bytes > MAX_BYTES {
            return Err(size_error());
        }
        if !record.fields.is_empty() {
            record.output.push(',');
        }
        if let Some(text) = value.wire_with_context(context) {
            let quote = text.is_empty()
                || text
                    .bytes()
                    .any(|b| matches!(b, b'(' | b')' | b',' | b'"' | b'\\' | b' ' | b'\t'..=b'\r'));
            let escapes = text.bytes().filter(|b| matches!(b, b'"' | b'\\')).count();
            if record.bytes
                + record.output.len()
                + text.len()
                + escapes
                + 2 * usize::from(quote)
                + 1
                > MAX_BYTES
            {
                return Err(size_error());
            }
            if quote {
                record.output.push('"');
            }
            for c in text.chars() {
                if c == '"' || c == '\\' {
                    record.output.push(c);
                }
                record.output.push(c);
            }
            if quote {
                record.output.push('"');
            }
        }
        record.fields.push((field.ty, value));
    }
    record.output.push(')');
    record.bytes += record.output.len();
    if record.bytes > MAX_BYTES {
        return Err(size_error());
    }
    Ok(Value::Record(Box::new(record)))
}

impl Record {
    pub fn len(&self) -> usize {
        self.fields.len()
    }
    pub fn field(&self, position: usize) -> Option<(Type, &Value)> {
        self.fields
            .get(position.checked_sub(1)?)
            .map(|(ty, value)| (*ty, value))
    }
    pub fn output(&self) -> &str {
        &self.output
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    pub(super) fn null_test(&self, negated: bool) -> bool {
        self.fields
            .iter()
            .all(|(_, v)| matches!(v, Value::Null) != negated)
    }

    pub(crate) fn binary(
        &self,
        encode: impl Fn(Type, &Value) -> Result<Option<Vec<u8>>>,
    ) -> Result<Vec<u8>> {
        let mut data = (self.len() as i32).to_be_bytes().to_vec();
        for position in 1..=self.len() {
            let (ty, value) = self.field(position).expect("in bounds");
            data.extend_from_slice(&field_oid(ty).to_be_bytes());
            let ty = if ty == Type::Unknown { Type::Text } else { ty };
            let bytes = encode(ty, value)?;
            if data.len() + 4 + bytes.as_ref().map_or(0, Vec::len) > MAX_BYTES {
                return Err(size_error());
            }
            let length = bytes.as_ref().map_or(-1, |b| b.len() as i32);
            data.extend_from_slice(&length.to_be_bytes());
            if let Some(bytes) = bytes {
                data.extend_from_slice(&bytes);
            }
        }
        Ok(data)
    }

    fn key(&self) -> impl Iterator<Item = (i32, i32, &Value)> {
        self.fields
            .iter()
            .map(|(ty, value)| (field_oid(*ty), ty.typmod(), value))
    }
}

// Value needs a total internal order. SQL comparison requires separate
// operator resolution and is rejected for anonymous records.
impl Ord for Record {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(other.key())
    }
}
impl PartialOrd for Record {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Record {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Record {}

#[test]
fn one_based_fields_keep_null_types_and_modifiers() {
    let mut catalog = crate::sql::Catalog::default();
    let result = crate::sql::run(
        "SELECT ROW(NULL::bigint, 'field'::varchar(7), 42, ROW('untagged'))",
        &mut catalog,
    )
    .unwrap();
    let Value::Record(record) = &result.rows[0][0] else {
        panic!("expected a record")
    };
    assert_eq!(record.len(), 4);
    assert_eq!(record.field(0), None);
    assert_eq!(record.field(1), Some((Type::Int8, &Value::Null)));
    assert_eq!(
        record.field(2),
        Some((Type::Varchar(Some(7)), &Value::Text("field".into())))
    );
    assert_eq!(record.field(3), Some((Type::Int4, &Value::Integer(42))));
    let Some((Type::Record, Value::Record(inner))) = record.field(4) else {
        panic!("expected nested record")
    };
    assert_eq!(inner.field(1).unwrap().0, Type::Unknown);
    assert_eq!(record.field(5), None);
}
