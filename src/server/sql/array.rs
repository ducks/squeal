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

use super::ranges::multirange::MultiKind;
use super::types::{EvaluationContext, Result, SqlError, Type, Value, cast_context};
use std::cmp::Ordering;

const MAX_DIMENSIONS: usize = 6;
pub(super) const MAX_ELEMENTS: usize = 10_000;
const MAX_INPUT: usize = 1024 * 1024;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const PG_MAX_ELEMENTS: usize = 0x3fff_ffff / std::mem::size_of::<usize>();

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Element {
    Bool,
    Bytea,
    Char,
    Int2,
    Oid,
    Float4,
    Float8,
    Date,
    Timestamp,
    Timestamptz,
    Enum(u32, u32),
    Composite(u32, u32),
    UserMultiRange(MultiKind, u32),
    PgLsn,
    Uuid,
    Json,
    Jsonb,
    Numeric,
    TsVector,
    TsQuery,
    Int4Range,
    Int8MultiRange,
    NumMultiRange,
    Int4MultiRange,
    Range(super::ranges::Kind),
    Scalar(super::discovery::Kind),
    Domain(super::domains::Domain),
    Bit(Option<u32>),
    Varbit(Option<u32>),
    Int4,
    Int8,
    Name,
    Text,
    Varchar(Option<u32>),
    Inet,
    Regtype,
}

impl Element {
    pub const ALL: &[Self] = &{
        let mut entries = [Self::Bool; Self::CORE.len() + super::discovery::KINDS.len()];
        let (core, extra) = entries.split_at_mut(Self::CORE.len());
        let mut j = 0;
        while j < core.len() {
            core[j] = Self::CORE[j];
            j += 1;
        }
        let mut i = 0;
        while i < extra.len() {
            extra[i] = Self::Scalar(super::discovery::KINDS[i]);
            i += 1;
        }
        entries
    };
    const CORE: &[Self] = &[
        Self::Domain(super::domains::Domain::CardinalNumber),
        Self::Domain(super::domains::Domain::CharacterData),
        Self::Domain(super::domains::Domain::SqlIdentifier),
        Self::Domain(super::domains::Domain::TimeStamp),
        Self::Domain(super::domains::Domain::YesOrNo),
        Self::Int4,
        Self::Int8,
        Self::Name,
        Self::Text,
        Self::Varchar(None),
        Self::Inet,
        Self::Bool,
        Self::Bytea,
        Self::Char,
        Self::Int2,
        Self::Oid,
        Self::Regtype,
        Self::Float4,
        Self::Float8,
        Self::Date,
        Self::Timestamp,
        Self::Timestamptz,
        Self::PgLsn,
        Self::Uuid,
        Self::Json,
        Self::Jsonb,
        Self::Numeric,
        Self::TsVector,
        Self::TsQuery,
        Self::Int4Range,
        Self::Int8MultiRange,
        Self::NumMultiRange,
        Self::Int4MultiRange,
        Self::Range(super::ranges::Kind::Numeric),
        Self::Range(super::ranges::Kind::Timestamp),
        Self::Range(super::ranges::Kind::Timestamptz),
        Self::Range(super::ranges::Kind::Date),
        Self::Range(super::ranges::Kind::Int8),
        Self::Bit(None),
        Self::Varbit(None),
    ];
    fn delimiter(self) -> u8 {
        match self {
            Self::Scalar(kind) => kind.delimiter(),
            _ => b',',
        }
    }
    pub fn from_element_oid(oid: i64) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|e| i64::from(e.ty().oid()) == oid)
    }

    pub fn ty(self) -> Type {
        match self {
            Self::Int4 => Type::Int4,
            Self::Bool => Type::Bool,
            Self::Bytea => Type::Bytea,
            Self::Char => Type::Char,
            Self::Int2 => Type::Int2,
            Self::Oid => Type::Oid,
            Self::Regtype => Type::Regtype,
            Self::Float4 => Type::Float4,
            Self::Float8 => Type::Float8,
            Self::Date => Type::Date,
            Self::Timestamp => Type::Timestamp(None),
            Self::Timestamptz => Type::Timestamptz(None),
            Self::Composite(oid, _) => Type::Composite(oid),
            Self::Enum(oid, _) => Type::Enum(oid),
            Self::UserMultiRange(kind, _) => Type::MultiRange(kind),
            Self::PgLsn => Type::PgLsn,
            Self::Uuid => Type::Uuid,
            Self::Json => Type::Json,
            Self::Jsonb => Type::Jsonb,
            Self::Numeric => Type::Numeric,
            Self::TsVector => Type::TsVector,
            Self::TsQuery => Type::TsQuery,
            Self::Int4Range => Type::Int4Range,
            Self::Int8MultiRange => Type::MultiRange(MultiKind::Int8),
            Self::NumMultiRange => Type::MultiRange(MultiKind::Numeric),
            Self::Int4MultiRange => Type::Int4MultiRange,
            Self::Range(kind) => Type::Range(kind),
            Self::Domain(d) => Type::Domain(d),
            Self::Scalar(kind) => Type::Scalar(kind),
            Self::Bit(n) => Type::Bit(n),
            Self::Varbit(n) => Type::Varbit(n),
            Self::Int8 => Type::Int8,
            Self::Name => Type::Name,
            Self::Text => Type::Text,
            Self::Varchar(length) => Type::Varchar(length),
            Self::Inet => Type::Inet,
        }
    }
    pub fn resolve(ty: Type, registry: Option<&super::enums::Registry>) -> Option<Self> {
        if let Type::Composite(id) = ty {
            return registry?.array_element(id);
        }
        if let Type::MultiRange(kind @ (MultiKind::User(..) | MultiKind::Text(_))) = ty {
            let element = registry?.array_element(kind.range().oid() as u32)?;
            return (element.ty() == ty).then_some(element);
        }
        Self::from_type(ty)
    }

    pub fn from_type(ty: Type) -> Option<Self> {
        Some(match ty {
            Type::Int4 => Self::Int4,
            Type::Bool => Self::Bool,
            Type::Bytea => Self::Bytea,
            Type::Char => Self::Char,
            Type::Int2 => Self::Int2,
            Type::Oid => Self::Oid,
            Type::Regtype => Self::Regtype,
            Type::Float4 => Self::Float4,
            Type::Float8 => Self::Float8,
            Type::Date => Self::Date,
            Type::Timestamp(None) => Self::Timestamp,
            Type::Timestamptz(None) => Self::Timestamptz,
            Type::PgLsn => Self::PgLsn,
            Type::Uuid => Self::Uuid,
            Type::Json => Self::Json,
            Type::Jsonb => Self::Jsonb,
            Type::Numeric => Self::Numeric,
            Type::TsVector => Self::TsVector,
            Type::TsQuery => Self::TsQuery,
            Type::Int4Range => Self::Int4Range,
            Type::MultiRange(MultiKind::Int8) => Self::Int8MultiRange,
            Type::MultiRange(MultiKind::Numeric) => Self::NumMultiRange,
            Type::Int4MultiRange => Self::Int4MultiRange,
            Type::Range(super::ranges::Kind::User(..)) => return None,
            Type::Range(kind) => Self::Range(kind),
            Type::Domain(d) => Self::Domain(d),
            Type::Scalar(kind) => Self::Scalar(kind),
            Type::Bit(n) => Self::Bit(n),
            Type::Varbit(n) => Self::Varbit(n),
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
            Self::Bool => 1000,
            Self::Bytea => 1001,
            Self::Char => 1002,
            Self::Int2 => 1005,
            Self::Oid => 1028,
            Self::Regtype => 2211,
            Self::Float4 => 1021,
            Self::Float8 => 1022,
            Self::Date => 1182,
            Self::Timestamp => 1115,
            Self::Timestamptz => 1185,
            Self::Composite(_, oid) | Self::Enum(_, oid) | Self::UserMultiRange(_, oid) => {
                oid as i32
            }
            Self::PgLsn => 3221,
            Self::Uuid => 2951,
            Self::Json => 199,
            Self::Jsonb => 3807,
            Self::Numeric => 1231,
            Self::TsVector => 3643,
            Self::TsQuery => 3645,
            Self::Int4Range => 3905,
            Self::Int8MultiRange => 6157,
            Self::NumMultiRange => 6151,
            Self::Int4MultiRange => 6150,
            Self::Range(kind) => kind.oid() + 1,
            Self::Domain(d) => d.array_oid(),
            Self::Scalar(kind) => kind.array_oid(),
            Self::Bit(_) => 1561,
            Self::Varbit(_) => 1563,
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
            Self::Domain(d) => d.array_name(),
            Self::Scalar(kind) => kind.array_name(),
            Self::Bool => "_bool",
            Self::Bytea => "_bytea",
            Self::Char => "_char",
            Self::Int2 => "_int2",
            Self::Oid => "_oid",
            Self::Regtype => "_regtype",
            Self::Float4 => "_float4",
            Self::Float8 => "_float8",
            Self::Date => "_date",
            Self::Timestamp => "_timestamp",
            Self::Timestamptz => "_timestamptz",
            Self::Enum(..) => "_enum",
            Self::Composite(..) => "_record",
            Self::UserMultiRange(..) => "_multirange",
            Self::PgLsn => "_pg_lsn",
            Self::Uuid => "_uuid",
            Self::Json => "_json",
            Self::Jsonb => "_jsonb",
            Self::Numeric => "_numeric",
            Self::TsVector => "_tsvector",
            Self::TsQuery => "_tsquery",
            Self::Int4Range => "_int4range",
            Self::Int8MultiRange => "_int8multirange",
            Self::NumMultiRange => "_nummultirange",
            Self::Int4MultiRange => "_int4multirange",
            Self::Range(super::ranges::Kind::User(..)) => "unsupported",
            Self::Range(super::ranges::Kind::Numeric) => "_numrange",
            Self::Range(super::ranges::Kind::Timestamp) => "_tsrange",
            Self::Range(super::ranges::Kind::Timestamptz) => "_tstzrange",
            Self::Range(super::ranges::Kind::Date) => "_daterange",
            Self::Range(super::ranges::Kind::Int8) => "_int8range",
            Self::Bit(_) => "_bit",
            Self::Varbit(_) => "_varbit",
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
            Self::Domain(d) => d.array_display_name(),
            Self::Scalar(kind) => kind.array_display_name(),
            Self::Bool => "boolean[]",
            Self::Bytea => "bytea[]",
            Self::Char => "\"char\"[]",
            Self::Int2 => "smallint[]",
            Self::Oid => "oid[]",
            Self::Regtype => "regtype[]",
            Self::Float4 => "real[]",
            Self::Float8 => "double precision[]",
            Self::Date => "date[]",
            Self::Timestamp => "timestamp without time zone[]",
            Self::Timestamptz => "timestamp with time zone[]",
            Self::Enum(..) => "enum[]",
            Self::Composite(..) => "record[]",
            Self::UserMultiRange(..) => "multirange[]",
            Self::PgLsn => "pg_lsn[]",
            Self::Uuid => "uuid[]",
            Self::Json => "json[]",
            Self::Jsonb => "jsonb[]",
            Self::Numeric => "numeric[]",
            Self::TsVector => "tsvector[]",
            Self::TsQuery => "tsquery[]",
            Self::Int4Range => "int4range[]",
            Self::Int8MultiRange => "int8multirange[]",
            Self::NumMultiRange => "nummultirange[]",
            Self::Int4MultiRange => "int4multirange[]",
            Self::Range(super::ranges::Kind::User(..)) => "unsupported",
            Self::Range(super::ranges::Kind::Numeric) => "numrange[]",
            Self::Range(super::ranges::Kind::Timestamp) => "tsrange[]",
            Self::Range(super::ranges::Kind::Timestamptz) => "tstzrange[]",
            Self::Range(super::ranges::Kind::Date) => "daterange[]",
            Self::Range(super::ranges::Kind::Int8) => "int8range[]",
            Self::Bit(_) => "bit[]",
            Self::Varbit(_) => "bit varying[]",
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
            Self::Bit(_) => Self::Bit(None),
            Self::Varbit(_) => Self::Varbit(None),
            _ => self,
        }
    }
    fn valid(self) -> bool {
        self.ty().valid_numeric_modifier()
            && !matches!(self, Self::Varchar(Some(length)) if length > i32::MAX as u32 - 4)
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
    delimiter: u8,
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
            c if c == self.delimiter => return Ok(Token::Delimiter),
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
                    Some(b'}' | b'{') => break,
                    Some(c) if c == self.delimiter => break,
                    None | Some(0) => return Err(self.ending()),
                    _ => return Err(self.malformed("Incorrectly quoted array element.")),
                }
            } else if !quoted && (byte == self.delimiter || byte == b'}') {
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
        delimiter: element.delimiter(),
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
                    return Err(reader.malformed(format!(
                        "Unexpected \"{}\" character.",
                        char::from(reader.delimiter)
                    )));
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
                    Token::Null
                        if matches!(
                            element,
                            Element::Domain(
                                super::domains::Domain::UserUuid(_)
                                    | super::domains::Domain::UserInt4(_)
                                    | super::domains::Domain::UserComposite(..)
                            )
                        ) =>
                    {
                        cast_context(Value::Null, Type::Unknown, element.ty(), false, context)?
                    }
                    Token::Null => Value::Null,
                    Token::Value(value) => cast_context(
                        Value::Text(value),
                        Type::Unknown,
                        element.ty(),
                        explicit && !matches!(element, Element::Domain(_)),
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
                output.push(array.element.delimiter().into());
            }
            if depth + 1 < array.dimensions.len() {
                level(array, depth + 1, index, output, context);
            } else {
                let value = &array.values[*index];
                *index += 1;
                if let Some(text) = value.wire_with_context(context) {
                    let quote = text.is_empty()
                        || text.eq_ignore_ascii_case("NULL")
                        || text.bytes().any(|b| {
                            space(b)
                                || b == array.element.delimiter()
                                || matches!(b, b'{' | b'}' | b'"' | b'\\')
                        });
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

pub(super) fn options(
    input: Value,
    mut project: impl FnMut(&[Value]) -> Result<Value>,
) -> Result<Value> {
    let mut values = match input {
        Value::Array(a) => a.values,
        Value::Null => vec![],
        _ => return Err(SqlError::new("XX000", "invalid options array")),
    };
    let mut bytes = 0usize;
    for value in &mut values {
        let Value::Text(option) = value else {
            return Err(SqlError::new("0A000", "null options are unsupported"));
        };
        let (name, argument) = option
            .split_once('=')
            .map_or((option.as_str(), Value::Null), |(key, value)| {
                (key, Value::Text(value.into()))
            });
        *value = project(&[Value::Text(name.into()), argument])?;
        if let Value::Text(s) = value {
            bytes = bytes.saturating_add(s.len());
            if bytes > MAX_INPUT {
                return Err(capacity("array memory limit exceeded"));
            }
        }
    }
    let dimensions = if values.is_empty() {
        vec![]
    } else {
        vec![Dimension {
            lower: 1,
            length: values.len(),
        }]
    };
    Ok(Value::Array(Box::new(Array {
        dimensions,
        values,
        element: Element::Text,
    })))
}

pub(super) fn prefix(prefix: Value, array: Value) -> Result<Value> {
    let Value::Text(prefix) = prefix else {
        return Err(SqlError::new("XX000", "invalid text prefix"));
    };
    let mut values = match array {
        Value::Array(array) => array.values,
        Value::Null => Vec::new(),
        _ => return Err(SqlError::new("XX000", "invalid array")),
    };
    let mut size = 0usize;
    for value in &mut values {
        if let Value::Text(text) = value {
            size = size.saturating_add(prefix.len()).saturating_add(text.len());
            if size > MAX_INPUT {
                return Err(capacity("array memory limit exceeded"));
            }
            text.insert_str(0, &prefix);
        }
    }
    let dimensions = if values.is_empty() {
        vec![]
    } else {
        vec![Dimension {
            length: values.len(),
            lower: 1,
        }]
    };
    Ok(Value::Array(Box::new(Array {
        values,
        dimensions,
        element: Element::Text,
    })))
}
pub(super) fn append(array: Value, item: Value, element: Element) -> Result<Value> {
    if matches!(&array, Value::Array(a) if a.dimensions.len()>1) {
        return Err(SqlError::new(
            "22000",
            "argument must be empty or one-dimensional array",
        ));
    }
    let single = Array {
        element,
        dimensions: vec![Dimension {
            length: 1,
            lower: 1,
        }],
        values: vec![item],
    };
    if bytes(&single) > MAX_BYTES {
        return Err(capacity("array memory limit exceeded"));
    }
    concat(array, Value::Array(Box::new(single)))
}

pub(super) fn concat(left: Value, right: Value) -> Result<Value> {
    let (mut a, b) = match (left, right) {
        (Value::Null, v) | (v, Value::Null) => return Ok(v),
        (Value::Array(a), Value::Array(b)) => (a, b),
        _ => return Err(SqlError::new("XX000", "invalid array concatenation")),
    };
    if a.dimensions.is_empty() {
        return Ok(Value::Array(b));
    }
    if b.dimensions.is_empty() {
        return Ok(Value::Array(a));
    }
    if a.dimensions.len() != b.dimensions.len() {
        return Err(SqlError::new(
            "0A000",
            "array concatenation across ranks is unsupported",
        ));
    }
    if a.dimensions[1..] != b.dimensions[1..] {
        return Err(SqlError::new(
            "2202E",
            "cannot concatenate incompatible arrays",
        ));
    }
    a.dimensions[0].length += b.dimensions[0].length;
    shape(&a.dimensions)?;
    if bytes(&a).saturating_add(bytes(&b)) > MAX_BYTES {
        return Err(capacity("array memory limit exceeded"));
    }
    a.values.extend(b.values);
    Ok(Value::Array(a))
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
        (
            Value::Record(_),
            Element::Composite(..) | Element::Domain(super::domains::Domain::UserComposite(..)),
        ) => true,
        (Value::Integer(value), Element::Int4) => i32::try_from(*value).is_ok(),
        (Value::Text(value), Element::Name) => !value.contains('\0') && value.len() <= 63,
        (Value::Text(value), Element::Text) => !value.contains('\0') && value.len() <= MAX_INPUT,
        (Value::Text(value), Element::Varchar(length)) => {
            value.len() <= MAX_INPUT && super::varchar::valid(value, length)
        }
        _ => super::engine::stored_value_valid(value, element.ty()),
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
                    Value::Text(s) | Value::Json(s) | Value::Bits(s) | Value::Scalar(_, s) => {
                        s.capacity()
                    }
                    Value::Record(v) => v.bytes(),
                    Value::Range(v) => v.bytes(),
                    Value::Int4MultiRange(_) | Value::MultiRange(_) => v.bytes(),
                    Value::Bytes(bytes) => bytes.capacity(),
                    Value::Jsonb(value) => super::jsonb::heap_bytes(value),
                    Value::TsVector(value) => value.bytes(),
                    Value::TsQuery(value) => value.bytes(),
                    Value::Numeric(value) => value.bytes(),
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
            Value::Json(_)
            | Value::Scalar(_, _)
            | Value::Bytes(_)
            | Value::Jsonb(_)
            | Value::TsVector(_)
            | Value::TsQuery(_)
            | Value::Range(_)
            | Value::MultiRange(_)
            | Value::Int4MultiRange(_)
            | Value::Bits(_)
            | Value::Record(_)
            | Value::Numeric(_) => value.bytes().saturating_mul(2).saturating_add(4),
            // A signed 64-bit integer is at most 20 digits including its
            // sign, plus one delimiter. NULL has no quoting overhead.
            Value::Integer(_) => 21,
            Value::Null => 5,
            _ => 76,
        })
        .fold(0usize, usize::saturating_add);
    heap_bytes(array)
        .saturating_add(elements)
        .saturating_add(array.values.len().saturating_mul(2 * MAX_DIMENSIONS))
        // Each dimension prefix has two signed i32 bounds, two brackets
        // and a colon. Include the equals sign and empty-array braces.
        .saturating_add(array.dimensions.len().saturating_mul(25))
        .saturating_add(3)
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

fn require_binary(element: Element) -> Result<()> {
    if matches!(
        element,
        Element::Domain(_)
            | Element::UserMultiRange(..)
            | Element::Scalar(_)
            | Element::Int4MultiRange
            | Element::NumMultiRange
            | Element::Int8MultiRange
    ) {
        return Err(SqlError::new(
            "0A000",
            format!("binary {} arrays are not supported", element.ty().name()),
        ));
    }
    Ok(())
}

pub fn decode(bytes: &[u8], element: Element) -> Result<Array> {
    decode_with_context(bytes, element, EvaluationContext::default())
}

pub fn decode_with_context(
    bytes: &[u8],
    element: Element,
    context: EvaluationContext,
) -> Result<Array> {
    require_binary(element)?;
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
        let name =
            Element::from_element_oid(i64::from(oid)).map_or("???", |e| e.ty().display_name());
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
    let mut charged = 0usize;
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
        let value = decode_element(raw, element, index, context)?;
        charged = charged.saturating_add(value.bytes());
        if charged > MAX_BYTES {
            return Err(capacity("array memory budget exceeded"));
        }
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

fn decode_element(
    raw: &[u8],
    element: Element,
    index: usize,
    context: EvaluationContext,
) -> Result<Value> {
    if let Element::Enum(oid, array) = element {
        let registry = context
            .enums
            .filter(|r| r.enum_array(array) == Some(element))
            .ok_or_else(|| SqlError::new("42704", "enum array type does not exist"))?;
        let label = std::str::from_utf8(raw)
            .map_err(|_| SqlError::new("22021", "enum label is not valid UTF8"))?;
        return Ok(Value::Enum(super::enums::input_with_path(
            label,
            oid,
            registry,
            context.search_path,
        )?));
    }
    let short = || SqlError::new("08P01", "insufficient data left in message");
    let extra = || {
        SqlError::new(
            "22P03",
            format!("improper binary format in array element {}", index + 1),
        )
    };
    let ty = element.ty();
    if ty.size() > 0 && element != Element::Name {
        match raw.len().cmp(&(ty.size() as usize)) {
            Ordering::Less => return Err(short()),
            Ordering::Greater => return Err(extra()),
            Ordering::Equal => {}
        }
    }
    Ok(match element {
        Element::Range(kind) => kind.decode(raw, |bound| {
            let scalar = Element::from_type(kind.subtype()).expect("registered range subtype");
            decode_element(bound, scalar, index, context)
        })?,
        Element::Bit(_) | Element::Varbit(_) => super::bits::decode(raw)?,
        Element::Bool => Value::Bool(raw[0] != 0),
        Element::Char => Value::Byte(raw[0]),
        Element::Int2 => {
            Value::Integer(i16::from_be_bytes(raw.try_into().expect("checked width")).into())
        }
        Element::Int4 => {
            Value::Integer(i32::from_be_bytes(raw.try_into().expect("checked width")).into())
        }
        Element::Regtype => {
            Value::TypeOid(u32::from_be_bytes(raw.try_into().expect("checked width")))
        }
        Element::Oid => {
            Value::Integer(u32::from_be_bytes(raw.try_into().expect("checked width")).into())
        }
        Element::Int8 => Value::Integer(i64::from_be_bytes(raw.try_into().expect("checked width"))),
        Element::Float4 => Value::Float4(super::float4::Float4::from_bits(u32::from_be_bytes(
            raw.try_into().expect("checked width"),
        ))),
        Element::Float8 => Value::Float8(super::float8::Float8::from_bits(u64::from_be_bytes(
            raw.try_into().expect("checked width"),
        ))),
        Element::PgLsn => Value::PgLsn(u64::from_be_bytes(raw.try_into().expect("checked width"))),
        Element::Uuid => Value::Uuid(super::uuid::Uuid::from_bytes(
            raw.try_into().expect("checked width"),
        )),
        Element::Bytea => Value::Bytes(raw.to_vec()),
        Element::Int4Range => Value::Int4Range(super::int4range::Int4Range::from_binary(raw)?),
        Element::Date => {
            let date = i32::from_be_bytes(raw.try_into().expect("checked width"));
            if !super::date::valid(date) {
                return Err(SqlError::new("22008", "date out of range"));
            }
            Value::Date(date)
        }
        Element::Timestamp => {
            let time = i64::from_be_bytes(raw.try_into().expect("checked width"));
            if !super::timestamp::valid_input(time) {
                return Err(SqlError::new("22008", "timestamp out of range"));
            }
            Value::Timestamp(time)
        }
        Element::Timestamptz => {
            let time = i64::from_be_bytes(raw.try_into().expect("checked width"));
            super::timestamptz::validate_input(time)?;
            Value::Timestamptz(time)
        }
        Element::TsQuery => Value::TsQuery(super::tsquery::from_binary(raw)?),
        Element::Enum(..)
        | Element::Composite(..)
        | Element::UserMultiRange(..)
        | Element::Domain(_)
        | Element::Int4MultiRange
        | Element::NumMultiRange
        | Element::Int8MultiRange
        | Element::Scalar(_)
        | Element::Numeric
        | Element::TsVector => {
            return Err(SqlError::new(
                "0A000",
                format!("binary {} parameters are not supported", ty.name()),
            ));
        }
        Element::Jsonb => {
            let (&version, payload) = raw.split_first().ok_or_else(short)?;
            if version != 1 {
                return Err(SqlError::new(
                    "XX000",
                    format!("unsupported jsonb version number {version}"),
                ));
            }
            let text = std::str::from_utf8(payload)
                .map_err(|_| SqlError::new("22021", "invalid JSONB encoding"))?;
            Value::Jsonb(Box::new(super::jsonb::input(text)?))
        }
        Element::Json | Element::Text | Element::Name | Element::Varchar(_) => {
            let text = std::str::from_utf8(raw)
                .map_err(|_| SqlError::new("22021", "array element is not valid UTF8"))?;
            if text.contains('\0') {
                return Err(SqlError::new("22021", "array element contains a zero byte"));
            }
            if element == Element::Name && text.len() >= 64 {
                return Err(SqlError::new("42622", "identifier too long"));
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
    })
}

pub fn encode(array: &Array) -> Result<Vec<u8>> {
    require_binary(array.element)?;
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
            Value::Enum(v) => v.label.as_bytes().to_vec(),
            Value::Bool(v) => vec![u8::from(*v)],
            Value::Byte(v) => vec![*v],
            Value::Bytes(v) => v.clone(),
            Value::Json(v) => v.as_bytes().to_vec(),
            Value::Jsonb(v) => {
                let mut raw = vec![1];
                raw.extend_from_slice(super::jsonb::output(v).as_bytes());
                raw
            }
            Value::Float4(v) => v.bits().to_be_bytes().to_vec(),
            Value::Float8(v) => v.bits().to_be_bytes().to_vec(),
            Value::PgLsn(v) => v.to_be_bytes().to_vec(),
            Value::Uuid(v) => v.binary(),
            Value::Numeric(v) => v.binary(),
            Value::TsVector(v) => v.binary(),
            Value::TsQuery(v) => v.binary(),
            Value::Int4Range(v) => v.binary(),
            Value::Bits(s) => super::bits::encode(s),
            Value::Range(v) => v.binary(|bound| {
                Ok(match bound {
                    Value::Numeric(n) => n.binary(),
                    Value::Integer(n) | Value::Timestamp(n) | Value::Timestamptz(n) => {
                        n.to_be_bytes().to_vec()
                    }
                    Value::Date(n) => n.to_be_bytes().to_vec(),
                    _ => return Err(SqlError::new("XX000", "invalid range bound")),
                })
            })?,
            Value::Timestamp(v) | Value::Timestamptz(v) => v.to_be_bytes().to_vec(),
            Value::Date(v) => v.to_be_bytes().to_vec(),
            Value::Integer(v) if array.element == Element::Int2 => {
                (*v as i16).to_be_bytes().to_vec()
            }
            Value::TypeOid(oid) => oid.to_be_bytes().to_vec(),
            Value::Integer(v) if array.element == Element::Oid => {
                (*v as u32).to_be_bytes().to_vec()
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
