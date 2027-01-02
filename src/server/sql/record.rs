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

// Rebuild cached text and allocation bounds from typed values during recovery.
impl serde::Serialize for Record {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serde::Serialize::serialize(&self.fields, serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Record {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let fields: Vec<(Type, Value)> = serde::Deserialize::deserialize(deserializer)?;
        if fields
            .iter()
            .any(|(ty, v)| !composite_field(*ty) || !super::engine::stored_value_valid(v, *ty))
        {
            return Err(serde::de::Error::custom("invalid stored composite field"));
        }
        let value = build(fields.into_iter().map(Ok), EvaluationContext::default())
            .map_err(|e| serde::de::Error::custom(e.message))?;
        let Value::Record(record) = value else {
            unreachable!()
        };
        Ok(*record)
    }
}

pub(super) fn composite_field(ty: Type) -> bool {
    if let Type::Array(element) = ty {
        return composite_field(element.ty());
    }
    matches!(
        ty,
        Type::Int2
            | Type::Int4
            | Type::Int8
            | Type::Text
            | Type::Name
            | Type::Scalar(super::discovery::Kind::Point)
            | Type::Varchar(_)
            | Type::Bool
            | Type::Date
            | Type::Float4
            | Type::Float8
            | Type::Varbit(_)
            | Type::Jsonb
            | Type::Bytea
            | Type::Numeric
            | Type::NumericModified { .. }
    )
}

pub(super) fn input(text: &str, oid: u32, context: EvaluationContext) -> Result<Value> {
    if text.len() > MAX_BYTES {
        return Err(size_error());
    }
    let descriptor = context
        .enums
        .and_then(|r| r.base.composites.get(&oid))
        .ok_or_else(|| SqlError::new("42704", "unknown composite type"))?;
    let malformed = |detail: &str| {
        SqlError::new("22P02", format!("malformed record literal: \"{text}\"")).detail(detail)
    };
    let mut chars = text.trim_ascii_start().chars().peekable();
    if chars.next() != Some('(') {
        return Err(malformed("Missing left parenthesis."));
    }
    let mut fields = Vec::with_capacity(descriptor.len());
    for (index, (_, ty)) in descriptor.iter().enumerate() {
        if index != 0 && chars.next() != Some(',') {
            return Err(malformed("Too few columns."));
        }
        if matches!(chars.peek(), Some(',' | ')')) {
            fields.push((*ty, Value::Null));
            continue;
        }
        let mut quoted = false;
        let mut field = String::new();
        let end = || malformed("Unexpected end of input.");
        loop {
            match chars.peek().copied().ok_or_else(end)? {
                ',' | ')' if !quoted => break,
                '\\' => {
                    chars.next();
                    field.push(chars.next().ok_or_else(end)?);
                }
                '"' => {
                    chars.next();
                    if quoted && chars.next_if_eq(&'"').is_some() {
                        field.push('"');
                    } else {
                        quoted = !quoted;
                    }
                }
                ch => {
                    chars.next();
                    field.push(ch);
                }
            }
        }
        fields.push((
            *ty,
            cast_context(Value::Text(field), Type::Unknown, *ty, false, context)?,
        ));
    }
    if chars.next() != Some(')') {
        return Err(malformed("Too many columns."));
    }
    if chars.any(|c| !c.is_ascii_whitespace()) {
        return Err(malformed("Junk after right parenthesis."));
    }
    build(fields.into_iter().map(Ok), context)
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
    build(
        fields
            .iter()
            .map(|field| Ok((field.ty, bind::evaluate(field, row, parameters, context)?))),
        context,
    )
}

pub(super) fn build(
    fields: impl ExactSizeIterator<Item = Result<(Type, Value)>>,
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
        let (ty, value) = field?;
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
            push_field(&mut record.output, &text);
            if record.bytes + record.output.len() + 1 > MAX_BYTES {
                return Err(size_error());
            }
        }
        record.fields.push((ty, value));
    }
    record.output.push(')');
    record.bytes += record.output.len();
    if record.bytes > MAX_BYTES {
        return Err(size_error());
    }
    Ok(Value::Record(Box::new(record)))
}

fn push_field(output: &mut String, text: &str) {
    let quote = text.is_empty()
        || text
            .bytes()
            .any(|b| matches!(b, b'(' | b')' | b',' | b'"' | b'\\' | b' ' | b'\t'..=b'\r'));
    if quote {
        output.push('"');
    }
    for c in text.chars() {
        if c == '"' || c == '\\' {
            output.push(c);
        }
        output.push(c);
    }
    if quote {
        output.push('"');
    }
}

impl Record {
    pub(super) fn into_fields(self) -> Vec<(Type, Value)> {
        self.fields
    }

    pub(super) fn matches_descriptor(&self, desc: &[(String, Type)]) -> bool {
        self.fields.len() == desc.len()
            && self
                .fields
                .iter()
                .zip(desc)
                .all(|((stored, value), (_, ty))| {
                    stored == ty && super::engine::stored_value_valid(value, *ty)
                })
    }

    // Keep varlena payloads outside the row until the receiver takes ownership.
    pub(super) fn indirect(&self, context: EvaluationContext) -> Result<Value> {
        enum Datum<'a> {
            Borrowed(&'a Value),
            Compressed(Vec<u8>, usize),
        }
        let mut data = Vec::with_capacity(self.fields.len());
        for (_, value) in &self.fields {
            if let Value::Text(text) = value {
                if text.len() >= 2048 {
                    if let Value::Bytes(bytes) = super::pglz::compress(text.as_bytes())? {
                        data.push(Datum::Compressed(bytes, text.len()));
                        continue;
                    }
                }
            }
            data.push(Datum::Borrowed(value));
        }
        let mut fields = Vec::with_capacity(data.len());
        for ((ty, _), datum) in self.fields.iter().zip(data) {
            let value = match datum {
                Datum::Borrowed(value) => value.clone(),
                Datum::Compressed(bytes, size) => {
                    let Value::Bytes(raw) = super::pglz::decompress(&bytes, size as i64, true)?
                    else {
                        return Err(SqlError::new("XX001", "invalid compressed datum"));
                    };
                    Value::Text(
                        String::from_utf8(raw)
                            .map_err(|_| SqlError::new("XX001", "invalid compressed text"))?,
                    )
                }
            };
            fields.push(Bound {
                ty: *ty,
                label: String::new(),
                kind: Kind::Literal(value),
            });
        }
        evaluate(&fields, &[], &[], context)
    }
    pub fn len(&self) -> usize {
        self.fields.len()
    }
    pub fn field(&self, position: usize) -> Option<(Type, &Value)> {
        self.fields
            .get(position.checked_sub(1)?)
            .map(|(ty, value)| (*ty, value))
    }
    pub fn output(&self, context: EvaluationContext) -> String {
        // Stored dates and floats follow the reader's display settings.
        if !self.fields.iter().any(|(ty, _)| {
            matches!(
                ty,
                Type::Date | Type::Float4 | Type::Float8 | Type::Array(_)
            )
        }) {
            return self.output.clone();
        }
        let mut output = String::from("(");
        for (index, (_, field)) in self.fields.iter().enumerate() {
            if index != 0 {
                output.push(',');
            }
            if let Some(text) = field.wire_with_context(context) {
                push_field(&mut output, &text);
            }
        }
        output.push(')');
        output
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

    fn key(&self) -> impl Iterator<Item = (i32, i32, bool, &Value)> {
        self.fields.iter().map(|(ty, value)| {
            (
                field_oid(*ty),
                ty.typmod(),
                matches!(value, Value::Null),
                value,
            )
        })
    }
}

// Internal total ordering is independent of SQL row constructor comparisons.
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

pub(super) fn membership(
    left: Bound,
    values: Vec<(Bound, usize, bool)>,
    negate: bool,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    fn combine(op: &str, mut terms: Vec<Bound>) -> Bound {
        if terms.len() == 1 {
            return terms.pop().unwrap();
        }
        let right = terms.split_off(terms.len() / 2);
        Bound {
            kind: Kind::Binary(
                op.into(),
                Box::new(combine(op, terms)),
                Box::new(combine(op, right)),
            ),
            ty: Type::Bool,
            label: "?column?".into(),
        }
    }
    let Kind::Row(fields) = &left.kind else {
        unreachable!()
    };
    if fields.is_empty()
        || values.is_empty()
        || fields.len().saturating_mul(values.len()) > 256
        || !fields.iter().all(|f| {
            matches!(
                f.kind,
                Kind::Column(_) | Kind::Literal(Value::Integer(_) | Value::Null)
            )
        })
    {
        return Err(SqlError::new("0A000", "unsupported row membership probe").at(position));
    }
    let mut alternatives = Vec::with_capacity(values.len());
    for (value, _, _) in values {
        let comparison = bind_comparison("=", left.clone(), value, position, context)?;
        let Kind::RowCompare(_, pairs) = comparison.kind else {
            unreachable!()
        };
        alternatives.push(combine("and", pairs));
    }
    let result = combine("or", alternatives);
    if negate {
        Ok(Bound {
            kind: Kind::Not(Box::new(result)),
            ty: Type::Bool,
            label: "?column?".into(),
        })
    } else {
        Ok(result)
    }
}

pub(super) fn bind_comparison(
    op: &str,
    left: Bound,
    right: Bound,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let (Kind::Row(left), Kind::Row(right)) = (left.kind, right.kind) else {
        return Err(SqlError::new(
            "42883",
            format!(
                "operator does not exist: {} {op} {}",
                left.ty.display_name(),
                right.ty.display_name()
            ),
        )
        .at(position));
    };
    if left.len() != right.len() {
        return Err(
            SqlError::new("42601", "unequal number of entries in row expressions").at(position),
        );
    }
    if left.is_empty() && !matches!(op, "is distinct from" | "is not distinct from") {
        return Err(SqlError::new("0A000", "cannot compare rows of zero length").at(position));
    }
    let mut pairs = Vec::with_capacity(left.len());
    for (a, b) in left.into_iter().zip(right) {
        if [a.ty, b.ty]
            .iter()
            .any(|t| matches!(t, Type::Record | Type::Hstore(_)))
        {
            return Err(
                SqlError::new("0A000", "unsupported row comparison field type").at(position),
            );
        }
        pairs.push(bind::comparison(op, a, b, position, context)?);
    }
    Ok(Bound {
        kind: Kind::RowCompare(op.into(), pairs),
        ty: Type::Bool,
        label: "?column?".into(),
    })
}

pub(super) fn compare(
    op: &str,
    pairs: &[Bound],
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    if matches!(
        op,
        "=" | "<>" | "!=" | "is distinct from" | "is not distinct from"
    ) {
        // A later unequal field overrides an earlier unknown equality.
        let equal = matches!(op, "=" | "is not distinct from");
        let mut result = Value::Bool(equal);
        for pair in pairs {
            let value = bind::evaluate(pair, row, parameters, context)?;
            if value == Value::Bool(!equal) {
                return Ok(value);
            }
            if value == Value::Null {
                result = Value::Null;
            }
        }
        return Ok(result);
    }
    for pair in pairs {
        let Kind::Binary(_, left, right) = &pair.kind else {
            return Err(SqlError::new("XX000", "invalid row comparison plan"));
        };
        let a = bind::evaluate(left, row, parameters, context)?;
        let b = bind::evaluate(right, row, parameters, context)?;
        match compare_values(&a, left.ty, &b, right.ty, context)? {
            None => return Ok(Value::Null),
            Some(Ordering::Less) => return Ok(Value::Bool(matches!(op, "<" | "<="))),
            Some(Ordering::Greater) => return Ok(Value::Bool(matches!(op, ">" | ">="))),
            Some(Ordering::Equal) => {}
        }
    }
    Ok(Value::Bool(matches!(op, "<=" | ">=")))
}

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

#[test]
fn stored_composite_checks_field_types_and_width() {
    let invalid = vec![(Type::Int2, Value::Integer(65536))];
    let encoded = serde_json::to_vec(&invalid).unwrap();
    assert!(serde_json::from_slice::<Record>(&encoded).is_err());
    let wide = vec![(Type::Text, Value::Null); MAX_FIELDS + 1];
    assert!(serde_json::from_slice::<Record>(&serde_json::to_vec(&wide).unwrap()).is_err());
    let encoded = serde_json::to_vec(&[(Type::Int4, Value::Null)]).unwrap();
    let record: Record = serde_json::from_slice(&encoded).unwrap();
    assert!(record.matches_descriptor(&[("x".into(), Type::Int4)]));
    assert!(!record.matches_descriptor(&[("x".into(), Type::Int8)]));
}
