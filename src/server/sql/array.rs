// Text tokenization, dimension checks, and comparison follow PostgreSQL 18.7
// arrayfuncs.c and arrayutils.c, translated to bounded Rust values.
// Portions Copyright (c) 1996-2026, PostgreSQL Global Development Group
// Portions Copyright (c) 1994, Regents of the University of California
// Permission to use, copy, modify, and distribute this software and its
// documentation for any purpose, without fee, and without a written agreement
// is hereby granted, provided that the above copyright notice and this
// paragraph and the following two paragraphs appear in all copies.
// IN NO EVENT SHALL THE UNIVERSITY OF CALIFORNIA BE LIABLE TO ANY PARTY FOR
// DIRECT, INDIRECT, SPECIAL, INCIDENTAL, OR CONSEQUENTIAL DAMAGES, INCLUDING
// LOST PROFITS, ARISING OUT OF THE USE OF THIS SOFTWARE AND ITS DOCUMENTATION,
// EVEN IF THE UNIVERSITY OF CALIFORNIA HAS BEEN ADVISED OF THE POSSIBILITY OF
// SUCH DAMAGE.
// THE UNIVERSITY OF CALIFORNIA SPECIFICALLY DISCLAIMS ANY WARRANTIES, INCLUDING,
// BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
// A PARTICULAR PURPOSE. THE SOFTWARE PROVIDED HEREUNDER IS ON AN "AS IS" BASIS,
// AND THE UNIVERSITY OF CALIFORNIA HAS NO OBLIGATIONS TO PROVIDE MAINTENANCE,
// SUPPORT, UPDATES, ENHANCEMENTS, OR MODIFICATIONS.

use super::types::{EvaluationContext, Result, SqlError, Type, Value, cast_context};
use std::cmp::Ordering;

const MAX_DIMENSIONS: usize = 6;
const MAX_ELEMENTS: usize = 10_000;
const MAX_INPUT: usize = 1024 * 1024;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const PG_MAX_ELEMENTS: usize = 0x3fff_ffff / std::mem::size_of::<usize>();

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Element {
    Int4,
    Int8,
    Name,
    Text,
    Varchar(Option<u32>),
    Inet,
}

impl Element {
    pub fn ty(self) -> Type {
        match self {
            Self::Int4 => Type::Int4,
            Self::Int8 => Type::Int8,
            Self::Name => Type::Name,
            Self::Text => Type::Text,
            Self::Varchar(length) => Type::Varchar(length),
            Self::Inet => Type::Inet,
        }
    }
    pub fn from_type(ty: Type) -> Option<Self> {
        Some(match ty {
            Type::Int4 => Self::Int4,
            Type::Int8 => Self::Int8,
            Type::Name => Self::Name,
            Type::Text => Self::Text,
            Type::Varchar(length) => Self::Varchar(length),
            Type::Inet => Self::Inet,
            _ => return None,
        })
    }
    pub fn oid(self) -> i32 {
        match self {
            Self::Int4 => 1007,
            Self::Int8 => 1016,
            Self::Name => 1003,
            Self::Text => 1009,
            Self::Varchar(_) => 1015,
            Self::Inet => 1041,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Int4 => "_int4",
            Self::Int8 => "_int8",
            Self::Name => "_name",
            Self::Text => "_text",
            Self::Varchar(_) => "_varchar",
            Self::Inet => "_inet",
        }
    }
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Int4 => "integer[]",
            Self::Int8 => "bigint[]",
            Self::Name => "name[]",
            Self::Text => "text[]",
            Self::Varchar(_) => "character varying[]",
            Self::Inet => "inet[]",
        }
    }
    pub fn base(self) -> Self {
        match self {
            Self::Varchar(_) => Self::Varchar(None),
            _ => self,
        }
    }
    fn valid(self) -> bool {
        !matches!(self, Self::Varchar(Some(length)) if length > i32::MAX as u32 - 4)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Dimension {
    pub length: usize,
    pub lower: i32,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Array {
    pub element: Element,
    pub dimensions: Vec<Dimension>,
    pub values: Vec<Value>,
}

impl PartialEq for Array {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Array {}
impl PartialOrd for Array {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Array {
    fn cmp(&self, other: &Self) -> Ordering {
        let types = self.element.base().cmp(&other.element.base());
        if types != Ordering::Equal {
            return types;
        }
        for (left, right) in self.values.iter().zip(&other.values) {
            let order = match (left, right) {
                (Value::Null, Value::Null) => Ordering::Equal,
                (Value::Null, _) => Ordering::Greater,
                (_, Value::Null) => Ordering::Less,
                _ => left.cmp(right),
            };
            if order != Ordering::Equal {
                return order;
            }
        }
        self.values
            .len()
            .cmp(&other.values.len())
            .then(self.dimensions.len().cmp(&other.dimensions.len()))
            .then_with(|| {
                self.dimensions
                    .iter()
                    .map(|d| d.length)
                    .cmp(other.dimensions.iter().map(|d| d.length))
            })
            .then_with(|| {
                self.dimensions
                    .iter()
                    .map(|d| d.lower)
                    .cmp(other.dimensions.iter().map(|d| d.lower))
            })
    }
}

fn limit(message: impl Into<String>) -> SqlError {
    SqlError::new("54000", message)
}
fn capacity(message: impl Into<String>) -> SqlError {
    // Input validation functions must not label a PostgreSQL-valid array
    // invalid merely because it exceeds this engine's supported capacity.
    SqlError::new("0A000", message)
}
fn pg_size_limit() -> SqlError {
    limit(format!(
        "array size exceeds the maximum allowed ({PG_MAX_ELEMENTS})"
    ))
}
fn space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}
fn dimension_limit() -> SqlError {
    limit("number of array dimensions exceeds the maximum allowed (6)")
}

struct Reader<'a> {
    original: &'a str,
    offset: usize,
}
impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.original.as_bytes().get(self.offset).copied()
    }
    fn skip_space(&mut self) {
        while self.peek().is_some_and(space) {
            self.offset += 1;
        }
    }
    fn malformed(&self, detail: impl Into<String>) -> SqlError {
        SqlError::new(
            "22P02",
            format!("malformed array literal: \"{}\"", self.original),
        )
        .detail(detail)
    }
    fn ending(&self) -> SqlError {
        self.malformed("Unexpected end of input.")
    }
    fn number(&mut self) -> Result<Option<i32>> {
        let start = self.offset;
        if matches!(self.peek(), Some(b'-' | b'+')) {
            self.offset += 1;
        }
        let digits = self.offset;
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.offset += 1;
        }
        if self.offset == digits {
            self.offset = start;
            return Ok(None);
        }
        self.original[start..self.offset]
            .parse::<i32>()
            .map(Some)
            .map_err(|_| limit("array bound is out of integer range"))
    }
    fn dimensions(&mut self) -> Result<Vec<Dimension>> {
        let mut result = Vec::new();
        loop {
            self.skip_space();
            if self.peek() != Some(b'[') {
                break;
            }
            self.offset += 1;
            if result.len() == MAX_DIMENSIONS {
                return Err(dimension_limit());
            }
            let first = self.number()?.ok_or_else(|| {
                self.malformed("\"[\" must introduce explicitly-specified array dimensions.")
            })?;
            let (lower, upper) = if self.peek() == Some(b':') {
                self.offset += 1;
                (
                    first,
                    self.number()?
                        .ok_or_else(|| self.malformed("Missing array dimension value."))?,
                )
            } else {
                (1, first)
            };
            if self.peek() != Some(b']') {
                return Err(self.malformed("Missing \"]\" after array dimensions."));
            }
            self.offset += 1;
            if upper < lower {
                return Err(SqlError::new(
                    "2202E",
                    "upper bound cannot be less than lower bound",
                ));
            }
            if upper == i32::MAX {
                return Err(limit(format!("array upper bound is too large: {upper}")));
            }
            let length = (upper as i64 - lower as i64 + 1) as u64;
            if length > i32::MAX as u64 {
                return Err(pg_size_limit());
            }
            if length > MAX_ELEMENTS as u64 {
                return Err(capacity("array element limit exceeded (10000)"));
            }
            result.push(Dimension {
                lower,
                length: length as usize,
            });
        }
        Ok(result)
    }
    fn token(&mut self) -> Result<Token> {
        self.skip_space();
        let first = self.peek().ok_or_else(|| self.ending())?;
        self.offset += 1;
        match first {
            b'{' => return Ok(Token::Start),
            b'}' => return Ok(Token::End),
            b',' => return Ok(Token::Delimiter),
            _ => {}
        }
        let quoted = first == b'"';
        if !quoted {
            self.offset -= 1;
        }
        let mut data = Vec::new();
        let mut trim = 0;
        let mut escaped = false;
        loop {
            let byte = self.peek().ok_or_else(|| self.ending())?;
            if byte == 0 {
                return Err(self.ending());
            }
            if byte == b'\\' {
                self.offset += 1;
                let next = self
                    .peek()
                    .filter(|b| *b != 0)
                    .ok_or_else(|| self.ending())?;
                data.push(next);
                self.offset += 1;
                trim = data.len();
                escaped = true;
            } else if quoted && byte == b'"' {
                self.offset += 1;
                self.skip_space();
                match self.peek() {
                    Some(b',' | b'}' | b'{') => break,
                    None | Some(0) => return Err(self.ending()),
                    _ => return Err(self.malformed("Incorrectly quoted array element.")),
                }
            } else if !quoted && matches!(byte, b',' | b'}') {
                data.truncate(trim);
                break;
            } else if !quoted && byte == b'{' {
                return Err(self.malformed("Unexpected \"{\" character."));
            } else if !quoted && byte == b'"' {
                return Err(self.malformed("Incorrectly quoted array element."));
            } else {
                data.push(byte);
                self.offset += 1;
                if !space(byte) {
                    trim = data.len();
                }
            }
        }
        let value = String::from_utf8(data)
            .map_err(|_| SqlError::new("22021", "array element is not valid UTF8"))?;
        if !quoted && !escaped && value.eq_ignore_ascii_case("NULL") {
            Ok(Token::Null)
        } else {
            Ok(Token::Value(value))
        }
    }
}
enum Token {
    Start,
    End,
    Delimiter,
    Null,
    Value(String),
}

pub fn input(
    text: &str,
    element: Element,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Array> {
    if text.len() > MAX_INPUT {
        return Err(capacity("array input limit exceeded (1048576 bytes)"));
    }
    if !element.valid() {
        return Err(SqlError::new(
            "22023",
            "invalid array element type modifier",
        ));
    }
    let mut reader = Reader {
        original: text,
        offset: 0,
    };
    let specified = reader.dimensions()?;
    let is_specified = !specified.is_empty();
    if is_specified {
        if reader.peek() != Some(b'=') {
            return Err(reader.malformed("Missing \"=\" after array dimensions."));
        }
        reader.offset += 1;
        reader.skip_space();
        if reader.peek() != Some(b'{') {
            return Err(reader.malformed("Array contents must start with \"{\"."));
        }
    } else if reader.peek() != Some(b'{') {
        return Err(reader.malformed("Array value must start with \"{\" or dimension information."));
    }
    let mut lengths = [None; MAX_DIMENSIONS];
    for (i, dim) in specified.iter().enumerate() {
        lengths[i] = Some(dim.length);
    }
    let mut ndim = specified.len();
    let mut frozen = is_specified;
    let mut nesting = 0;
    let mut counts = [0usize; MAX_DIMENSIONS];
    let mut expect_delimiter = false;
    let mut values = Vec::new();
    let mut charged = 0usize;
    let mismatch = |reader: &Reader<'_>| {
        reader.malformed(if is_specified {
            "Specified array dimensions do not match array contents."
        } else {
            "Multidimensional arrays must have sub-arrays with matching dimensions."
        })
    };
    loop {
        match reader.token()? {
            Token::Start => {
                if expect_delimiter {
                    return Err(reader.malformed("Unexpected \"{\" character."));
                }
                if nesting == MAX_DIMENSIONS {
                    return Err(dimension_limit());
                }
                counts[nesting] = 0;
                nesting += 1;
                if nesting > ndim {
                    if frozen {
                        return Err(mismatch(&reader));
                    }
                    ndim = nesting;
                }
            }
            Token::End => {
                if counts[nesting - 1] > 0 && !expect_delimiter {
                    return Err(reader.malformed("Unexpected \"}\" character."));
                }
                nesting -= 1;
                if nesting > 0 {
                    counts[nesting - 1] += 1;
                }
                match lengths[nesting] {
                    Some(length) if length != counts[nesting] => return Err(mismatch(&reader)),
                    None => lengths[nesting] = Some(counts[nesting]),
                    _ => {}
                }
                expect_delimiter = true;
                if nesting == 0 {
                    break;
                }
            }
            Token::Delimiter => {
                if !expect_delimiter {
                    return Err(reader.malformed("Unexpected \",\" character."));
                }
                expect_delimiter = false;
            }
            token @ (Token::Null | Token::Value(_)) => {
                if expect_delimiter {
                    return Err(reader.malformed("Unexpected array element."));
                }
                if values.len() == MAX_ELEMENTS {
                    return Err(capacity("array element limit exceeded (10000)"));
                }
                let value = match token {
                    Token::Null => Value::Null,
                    Token::Value(value) => cast_context(
                        Value::Text(value),
                        Type::Unknown,
                        element.ty(),
                        explicit,
                        context,
                    )?,
                    _ => unreachable!(),
                };
                charged = charged.saturating_add(value.bytes().saturating_mul(2).saturating_add(4));
                if charged > MAX_BYTES {
                    return Err(capacity("array memory budget exceeded"));
                }
                values.push(value);
                frozen = true;
                if nesting != ndim {
                    return Err(mismatch(&reader));
                }
                counts[nesting - 1] += 1;
                expect_delimiter = true;
            }
        }
    }
    reader.skip_space();
    if reader.peek().is_some() {
        return Err(reader.malformed("Junk after closing right brace."));
    }
    let dimensions = if values.is_empty() {
        Vec::new()
    } else if is_specified {
        specified
    } else {
        lengths[..ndim]
            .iter()
            .map(|length| Dimension {
                length: length.unwrap_or(0),
                lower: 1,
            })
            .collect()
    };
    let array = Array {
        element,
        dimensions,
        values,
    };
    if !valid(&array, element) {
        return Err(capacity("invalid or oversized array"));
    }
    Ok(array)
}

pub fn output(array: &Array, context: EvaluationContext) -> String {
    if array.values.is_empty() {
        return "{}".into();
    }
    let mut result = String::new();
    if array.dimensions.iter().any(|dim| dim.lower != 1) {
        for dim in &array.dimensions {
            result.push_str(&format!(
                "[{}:{}]",
                dim.lower,
                dim.lower as i64 + dim.length as i64 - 1
            ));
        }
        result.push('=');
    }
    fn level(
        array: &Array,
        depth: usize,
        index: &mut usize,
        output: &mut String,
        context: EvaluationContext,
    ) {
        output.push('{');
        for i in 0..array.dimensions[depth].length {
            if i > 0 {
                output.push(',');
            }
            if depth + 1 < array.dimensions.len() {
                level(array, depth + 1, index, output, context);
            } else {
                let value = &array.values[*index];
                *index += 1;
                if let Some(text) = value.wire_with_context(context) {
                    let quote = text.is_empty()
                        || text.eq_ignore_ascii_case("NULL")
                        || text
                            .bytes()
                            .any(|b| space(b) || matches!(b, b'{' | b'}' | b',' | b'"' | b'\\'));
                    if quote {
                        output.push('"');
                    }
                    for ch in text.chars() {
                        if matches!(ch, '"' | '\\') {
                            output.push('\\');
                        }
                        output.push(ch);
                    }
                    if quote {
                        output.push('"');
                    }
                } else {
                    output.push_str("NULL");
                }
            }
        }
        output.push('}');
    }
    level(array, 0, &mut 0, &mut result, context);
    result
}

fn shape(dimensions: &[Dimension]) -> Result<usize> {
    if dimensions.len() > MAX_DIMENSIONS {
        return Err(dimension_limit());
    }
    if dimensions.is_empty() {
        return Ok(0);
    }
    let mut count = 1usize;
    for dim in dimensions {
        i32::try_from(dim.length).map_err(|_| pg_size_limit())?;
        count = count
            .checked_mul(dim.length)
            .filter(|count| *count <= i32::MAX as usize)
            .ok_or_else(pg_size_limit)?;
    }
    if count > PG_MAX_ELEMENTS {
        return Err(pg_size_limit());
    }
    for dim in dimensions {
        let length = dim.length as i32;
        if dim.lower.checked_add(length).is_none() {
            return Err(limit(format!(
                "array lower bound is too large: {}",
                dim.lower
            )));
        }
    }
    if count > MAX_ELEMENTS {
        return Err(capacity("array element limit exceeded (10000)"));
    }
    Ok(count)
}

pub fn valid(array: &Array, element: Element) -> bool {
    if !element.valid()
        || array.element != element
        || array.values.len() > MAX_ELEMENTS
        || shape(&array.dimensions).ok() != Some(array.values.len())
        || (array.values.is_empty() && !array.dimensions.is_empty())
    {
        return false;
    }
    if !array.values.iter().all(|value| match (value, element) {
        (Value::Null, _) | (Value::Integer(_), Element::Int8) => true,
        (Value::Integer(value), Element::Int4) => i32::try_from(*value).is_ok(),
        (Value::Text(value), Element::Name) => !value.contains('\0') && value.len() <= 63,
        (Value::Text(value), Element::Text) => !value.contains('\0') && value.len() <= MAX_INPUT,
        (Value::Text(value), Element::Varchar(length)) => {
            value.len() <= MAX_INPUT && super::varchar::valid(value, length)
        }
        (Value::Inet(value), Element::Inet) => value.valid(),
        _ => false,
    }) {
        return false;
    }
    bytes(array) <= MAX_BYTES
}

pub fn heap_bytes(array: &Array) -> usize {
    std::mem::size_of::<Array>()
        .saturating_add(
            array
                .dimensions
                .capacity()
                .saturating_mul(std::mem::size_of::<Dimension>()),
        )
        .saturating_add(
            array
                .values
                .capacity()
                .saturating_mul(std::mem::size_of::<Value>()),
        )
        .saturating_add(
            array
                .values
                .iter()
                .map(|v| match v {
                    Value::Text(s) => s.capacity(),
                    _ => 0,
                })
                .fold(0usize, usize::saturating_add),
        )
}

pub fn bytes(array: &Array) -> usize {
    // Charge retained vectors and the worst-case quoted/escaped representation.
    // This does not call Value::bytes recursively on malformed nested arrays.
    let elements = array
        .values
        .iter()
        .map(|value| match value {
            Value::Text(text) => text.len().saturating_mul(2).saturating_add(4),
            _ => 76,
        })
        .fold(0usize, usize::saturating_add);
    heap_bytes(array)
        .saturating_add(elements)
        .saturating_add(array.values.len().saturating_mul(2 * MAX_DIMENSIONS))
        .saturating_add(512)
}

struct Binary<'a> {
    input: &'a [u8],
    offset: usize,
}
impl<'a> Binary<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self
            .offset
            .checked_add(length)
            .ok_or_else(|| SqlError::new("08P01", "insufficient data left in message"))?;
        let bytes = self
            .input
            .get(self.offset..end)
            .ok_or_else(|| SqlError::new("08P01", "insufficient data left in message"))?;
        self.offset = end;
        Ok(bytes)
    }
    fn int(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(
            self.take(4)?.try_into().expect("checked width"),
        ))
    }
}

pub fn decode(bytes: &[u8], element: Element) -> Result<Array> {
    if bytes.len() > MAX_INPUT {
        return Err(capacity("array input limit exceeded (1048576 bytes)"));
    }
    if !element.valid() {
        return Err(SqlError::new(
            "22023",
            "invalid array element type modifier",
        ));
    }
    let mut reader = Binary {
        input: bytes,
        offset: 0,
    };
    let ndim = reader.int()?;
    if ndim < 0 {
        return Err(SqlError::new(
            "22P03",
            format!("invalid number of dimensions: {ndim}"),
        ));
    }
    if ndim as usize > MAX_DIMENSIONS {
        return Err(limit(format!(
            "number of array dimensions ({ndim}) exceeds the maximum allowed (6)"
        )));
    }
    if ![0, 1].contains(&reader.int()?) {
        return Err(SqlError::new("22P03", "invalid array flags"));
    }
    let oid = reader.int()? as u32;
    let expected = element.ty().oid() as u32;
    if oid != expected && oid < 10_000 {
        let name = match oid {
            23 => "integer",
            20 => "bigint",
            19 => "name",
            25 => "text",
            1043 => "character varying",
            869 => "inet",
            _ => "???",
        };
        return Err(SqlError::new(
            "42804",
            format!(
                "binary data has array element type {oid} ({name}) instead of expected {expected} ({})",
                element.ty().display_name()
            ),
        ));
    }
    let mut dimensions = Vec::new();
    for _ in 0..ndim {
        let length = reader.int()?;
        let lower = reader.int()?;
        if length < 0 {
            return Err(pg_size_limit());
        }
        dimensions.push(Dimension {
            length: length as usize,
            lower,
        });
    }
    let count = shape(&dimensions)?;
    let mut values = Vec::with_capacity(count);
    for index in 0..count {
        let length = reader.int()?;
        if length == -1 {
            values.push(Value::Null);
            continue;
        }
        if length < -1 || length as usize > bytes.len() - reader.offset {
            return Err(SqlError::new("22P03", "insufficient data left in message"));
        }
        let raw = reader.take(length as usize)?;
        let short = || SqlError::new("08P01", "insufficient data left in message");
        let extra = || {
            SqlError::new(
                "22P03",
                format!("improper binary format in array element {}", index + 1),
            )
        };
        let value = match element {
            Element::Int4 => {
                if raw.len() < 4 {
                    return Err(short());
                }
                if raw.len() > 4 {
                    return Err(extra());
                }
                Value::Integer(i32::from_be_bytes(raw.try_into().expect("checked width")) as i64)
            }
            Element::Int8 => {
                if raw.len() < 8 {
                    return Err(short());
                }
                if raw.len() > 8 {
                    return Err(extra());
                }
                Value::Integer(i64::from_be_bytes(raw.try_into().expect("checked width")))
            }
            Element::Text | Element::Name | Element::Varchar(_) => {
                let text = std::str::from_utf8(raw)
                    .map_err(|_| SqlError::new("22021", "array element is not valid UTF8"))?;
                if text.contains('\0') {
                    return Err(SqlError::new("22021", "array element contains a zero byte"));
                }
                cast_context(
                    Value::Text(text.into()),
                    Type::Unknown,
                    element.ty(),
                    false,
                    EvaluationContext::default(),
                )?
            }
            Element::Inet => Value::Inet(super::inet::decode(raw)?),
        };
        values.push(value);
    }
    if reader.offset != bytes.len() {
        return Err(SqlError::new(
            "22P03",
            "incorrect binary data format in bind parameter",
        ));
    }
    if count == 0 {
        dimensions.clear();
    }
    let array = Array {
        element,
        dimensions,
        values,
    };
    if !valid(&array, element) {
        return Err(capacity("invalid or oversized array"));
    }
    Ok(array)
}

pub fn encode(array: &Array) -> Result<Vec<u8>> {
    if !valid(array, array.element) {
        return Err(SqlError::new("XX000", "invalid array result"));
    }
    let mut result = Vec::new();
    result.extend_from_slice(&(array.dimensions.len() as i32).to_be_bytes());
    result.extend_from_slice(&i32::from(array.values.contains(&Value::Null)).to_be_bytes());
    result.extend_from_slice(&array.element.ty().oid().to_be_bytes());
    for dim in &array.dimensions {
        result.extend_from_slice(&(dim.length as i32).to_be_bytes());
        result.extend_from_slice(&dim.lower.to_be_bytes());
    }
    for value in &array.values {
        let raw = match value {
            Value::Null => {
                result.extend_from_slice(&(-1i32).to_be_bytes());
                continue;
            }
            Value::Integer(value) if array.element == Element::Int4 => {
                (*value as i32).to_be_bytes().to_vec()
            }
            Value::Integer(value) => value.to_be_bytes().to_vec(),
            Value::Text(value) => value.as_bytes().to_vec(),
            Value::Inet(value) => value.binary(),
            _ => return Err(SqlError::new("XX000", "invalid array element")),
        };
        result.extend_from_slice(&(raw.len() as i32).to_be_bytes());
        result.extend_from_slice(&raw);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(text: &str, element: Element) -> Array {
        input(text, element, false, EvaluationContext::default()).unwrap()
    }
    #[test]
    fn dimensions_nulls_escaping_and_binary_round_trip() {
        for (text, element, rendered) in [
            ("{{1,NULL},{3,4}}", Element::Int4, "{{1,NULL},{3,4}}"),
            (
                " [0:1][-2:-1] = {{1,2},{3,4}} ",
                Element::Int8,
                "[0:1][-2:-1]={{1,2},{3,4}}",
            ),
            ("{{},{}}", Element::Text, "{}"),
            (
                r#"{NULL,"NULL","",a\,b,"a\\b", a b ,\ x\ }"#,
                Element::Text,
                r#"{NULL,"NULL","","a,b","a\\b","a b"," x "}"#,
            ),
            ("{é,東京,😀}", Element::Varchar(Some(3)), "{é,東京,😀}"),
            (
                "{127.0.0.1,2001:db8::1/64,NULL}",
                Element::Inet,
                "{127.0.0.1,2001:db8::1/64,NULL}",
            ),
        ] {
            let array = read(text, element);
            assert!(valid(&array, element));
            assert_eq!(output(&array, EvaluationContext::default()), rendered);
            assert_eq!(decode(&encode(&array).unwrap(), element).unwrap(), array);
            assert!(bytes(&array) >= heap_bytes(&array) + rendered.len());
        }
        let mut flags_zero = encode(&read("{NULL}", Element::Int4)).unwrap();
        flags_zero[4..8].fill(0);
        assert_eq!(
            decode(&flags_zero, Element::Int4).unwrap().values,
            vec![Value::Null]
        );
    }
    #[test]
    fn comparison_uses_nulls_last_then_shape() {
        assert!(read("{1,2}", Element::Int4) < read("{1,NULL}", Element::Int4));
        assert!(read("{1}", Element::Int4) < read("{1,1}", Element::Int4));
        assert!(read("{1,2}", Element::Int4) < read("{{1,2}}", Element::Int4));
        assert!(read("[0:1]={1,2}", Element::Int4) < read("{1,2}", Element::Int4));
        assert!(read("{10.255.255.255/8}", Element::Inet) < read("{10.0.0.0/16}", Element::Inet));
    }
    #[test]
    fn malformed_and_oversized_values_fail_without_flattening_shape() {
        for text in [
            "{{1},{2,3}}",
            "{1,}",
            "{,}",
            "[2]={1}",
            "{1}{2}",
            "{\"a\"b}",
        ] {
            assert_eq!(
                input(text, Element::Text, false, EvaluationContext::default())
                    .unwrap_err()
                    .code,
                "22P02",
                "{text}"
            );
        }
        for text in [
            "{{{{{{{1}}}}}}}",
            "[2147483647:2147483647]={1}",
            "[-2147483648:2147483646]={1}",
        ] {
            assert_eq!(
                input(text, Element::Int4, false, EvaluationContext::default())
                    .unwrap_err()
                    .code,
                "54000",
                "{text}"
            );
        }
        assert_eq!(
            input(
                "[1:0]={}",
                Element::Int4,
                false,
                EvaluationContext::default()
            )
            .unwrap_err()
            .code,
            "2202E"
        );
        assert_eq!(
            input(
                "{abcd}",
                Element::Varchar(Some(2)),
                false,
                EvaluationContext::default()
            )
            .unwrap_err()
            .code,
            "22001"
        );
        assert_eq!(
            input(
                "{abcd}",
                Element::Varchar(Some(2)),
                true,
                EvaluationContext::default()
            )
            .unwrap()
            .values,
            vec![Value::Text("ab".into())]
        );
        let mut array = read("{1}", Element::Int4);
        array.dimensions[0].lower = i32::MAX;
        assert!(!valid(&array, Element::Int4));
        assert!(encode(&array).is_err());
        array.dimensions[0].lower = 1;
        array.values[0] = Value::Text("wrong".into());
        assert!(!valid(&array, Element::Int4));
    }

    #[test]
    fn runtime_zero_length_varchar_input_preserves_shape() {
        let array = read(r#"{"", "   ", NULL}"#, Element::Varchar(Some(0)));
        assert_eq!(
            array.values,
            vec![
                Value::Text(String::new()),
                Value::Text(String::new()),
                Value::Null
            ]
        );
        assert!(valid(&array, Element::Varchar(Some(0))));
        assert_eq!(
            input(
                "{x}",
                Element::Varchar(Some(0)),
                false,
                EvaluationContext::default()
            )
            .unwrap_err()
            .code,
            "22001"
        );
    }

    #[test]
    fn engine_capacity_is_not_reported_as_invalid_postgres_input() {
        let text = format!("{{{}}}", vec!["1"; MAX_ELEMENTS + 1].join(","));
        assert_eq!(
            input(&text, Element::Int4, false, EvaluationContext::default())
                .unwrap_err()
                .code,
            "0A000"
        );
        let mut catalog = crate::sql::Catalog::default();
        for query in [
            format!("SELECT pg_input_is_valid('{text}', 'integer[]')"),
            format!("SELECT * FROM pg_input_error_info('{text}', 'integer[]')"),
        ] {
            assert_eq!(
                crate::sql::run(&query, &mut catalog).err().unwrap().code,
                "0A000"
            );
        }
        let result = crate::sql::run(
            "SELECT pg_input_is_valid('{{{{{{{1}}}}}}}', 'integer[]')",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(result.rows, vec![vec![Value::Bool(false)]]);
        let large = format!("{{{}}}", "a".repeat(MAX_INPUT));
        assert_eq!(
            input(&large, Element::Text, false, EvaluationContext::default())
                .unwrap_err()
                .code,
            "0A000"
        );
        assert_eq!(
            decode(&vec![0; MAX_INPUT + 1], Element::Text)
                .unwrap_err()
                .code,
            "0A000"
        );
        let mut header = Vec::new();
        for field in [1i32, 0, 23, MAX_ELEMENTS as i32 + 1, 1] {
            header.extend_from_slice(&field.to_be_bytes());
        }
        assert_eq!(decode(&header, Element::Int4).unwrap_err().code, "0A000");
        header[12..16].copy_from_slice(&(-1i32).to_be_bytes());
        assert_eq!(decode(&header, Element::Int4).unwrap_err().code, "54000");
        header[12..16].copy_from_slice(&1i32.to_be_bytes());
        header[16..20].copy_from_slice(&i32::MAX.to_be_bytes());
        assert_eq!(decode(&header, Element::Int4).unwrap_err().code, "54000");
        let mut empty = Vec::new();
        for field in [2i32, 0, 23, MAX_ELEMENTS as i32 + 1, 1, 0, 1] {
            empty.extend_from_slice(&field.to_be_bytes());
        }
        assert!(decode(&empty, Element::Int4).unwrap().dimensions.is_empty());
    }
}
