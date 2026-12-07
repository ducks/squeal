// Numeric normalization, Unicode handling and container comparison follow
// PostgreSQL 18.7 numeric.c, jsonapi.c and jsonb_util.c.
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

use super::types::{Result, SqlError};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cmp::Ordering;

const MAX_INPUT: usize = 1024 * 1024;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_DEPTH: usize = 128;
const MAX_SCALE: u16 = 16383;
const MAX_BEFORE_DECIMAL: i32 = 131072;

#[derive(Clone, Debug)]
pub struct Jsonb {
    root: Node,
}

#[derive(Clone, Debug)]
enum Node {
    Null,
    String(String),
    Number(Number),
    Bool(bool),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
}

#[derive(Clone, Debug)]
struct Number {
    negative: bool,
    // Significant decimal digits, without leading or trailing zeros. Empty is
    // zero. The decimal point is measured from the first significant digit.
    digits: String,
    point: i32,
    scale: u16,
}

fn numeric_overflow() -> SqlError {
    SqlError::new("22003", "value overflows numeric format")
}

impl Number {
    fn input(text: &str) -> Result<Self> {
        let negative = text.starts_with('-');
        let text = text.strip_prefix('-').unwrap_or(text);
        let (mantissa, exponent) = match text.find(['e', 'E']) {
            Some(index) => {
                let exponent = &text[index + 1..];
                let negative = exponent.starts_with('-');
                let exponent = exponent.strip_prefix(['-', '+']).unwrap_or(exponent);
                let mut magnitude = 0i64;
                for digit in exponent.bytes() {
                    magnitude = magnitude * 10 + (digit - b'0') as i64;
                    if magnitude > i32::MAX as i64 / 2 {
                        return Err(numeric_overflow());
                    }
                }
                (
                    &text[..index],
                    if negative { -magnitude } else { magnitude },
                )
            }
            None => (text, 0),
        };
        let point = mantissa.find('.').unwrap_or(mantissa.len());
        let fraction = if point < mantissa.len() {
            mantissa.len() - point - 1
        } else {
            0
        };
        let scale = (fraction as i64 - exponent).max(0);
        if scale > MAX_SCALE as i64 {
            return Err(numeric_overflow());
        }
        let digits: String = mantissa.chars().filter(|ch| *ch != '.').collect();
        let Some(first) = digits.bytes().position(|digit| digit != b'0') else {
            return Ok(Self {
                negative: false,
                digits: String::new(),
                point: 0,
                scale: scale as u16,
            });
        };
        let last = digits
            .bytes()
            .rposition(|digit| digit != b'0')
            .expect("nonzero digit");
        let point = point as i64 + exponent - first as i64;
        // PostgreSQL stores the base-10000 weight in a signed 16-bit field.
        let weight = (point - 1).div_euclid(4);
        if !(i16::MIN as i64..=i16::MAX as i64).contains(&weight) {
            return Err(numeric_overflow());
        }
        Ok(Self {
            negative,
            digits: digits[first..=last].to_owned(),
            point: point as i32,
            scale: scale as u16,
        })
    }

    fn valid(&self) -> bool {
        if self.scale > MAX_SCALE {
            return false;
        }
        if self.digits.is_empty() {
            return !self.negative && self.point == 0;
        }
        self.point <= MAX_BEFORE_DECIMAL
            && self.point > -(MAX_SCALE as i32)
            && self.digits.len() as i64 <= self.point as i64 + self.scale as i64
            && self.digits.bytes().all(|digit| digit.is_ascii_digit())
            && !self.digits.starts_with('0')
            && !self.digits.ends_with('0')
    }

    fn rendered_len(&self) -> usize {
        usize::from(self.negative)
            .saturating_add(self.point.max(1) as usize)
            .saturating_add(if self.scale == 0 {
                0
            } else {
                1 + self.scale as usize
            })
    }

    fn write(&self, out: &mut String) {
        if self.negative {
            out.push('-');
        }
        if self.point <= 0 || self.digits.is_empty() {
            out.push('0');
        } else {
            let count = (self.point as usize).min(self.digits.len());
            out.push_str(&self.digits[..count]);
            out.extend(std::iter::repeat_n('0', self.point as usize - count));
        }
        if self.scale > 0 {
            out.push('.');
            for offset in 0..self.scale as i32 {
                let index = self.point + offset;
                let digit = if index < 0 {
                    b'0'
                } else {
                    self.digits
                        .as_bytes()
                        .get(index as usize)
                        .copied()
                        .unwrap_or(b'0')
                };
                out.push(digit as char);
            }
        }
    }

    fn compare(&self, other: &Self) -> Ordering {
        match (self.digits.is_empty(), other.digits.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => {
                return if other.negative {
                    Ordering::Greater
                } else {
                    Ordering::Less
                };
            }
            (false, true) => {
                return if self.negative {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
            }
            _ => {}
        }
        if self.negative != other.negative {
            return if self.negative {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        let magnitude = self.point.cmp(&other.point).then_with(|| {
            let length = self.digits.len().max(other.digits.len());
            self.digits
                .bytes()
                .chain(std::iter::repeat(b'0'))
                .take(length)
                .cmp(
                    other
                        .digits
                        .bytes()
                        .chain(std::iter::repeat(b'0'))
                        .take(length),
                )
        });
        if self.negative {
            magnitude.reverse()
        } else {
            magnitude
        }
    }
}

fn key_order(left: &str, right: &str) -> Ordering {
    left.len()
        .cmp(&right.len())
        .then_with(|| left.as_bytes().cmp(right.as_bytes()))
}

impl Node {
    fn rank(&self) -> u8 {
        match self {
            Self::Null => 0,
            Self::String(_) => 1,
            Self::Number(_) => 2,
            Self::Bool(_) => 3,
            Self::Array(_) => 16,
            Self::Object(_) => 17,
        }
    }
    fn compare(&self, other: &Self) -> Ordering {
        if self.rank() != other.rank() {
            return self.rank().cmp(&other.rank());
        }
        match (self, other) {
            (Self::Null, Self::Null) => Ordering::Equal,
            (Self::String(a), Self::String(b)) => a.cmp(b),
            (Self::Number(a), Self::Number(b)) => a.compare(b),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Array(a), Self::Array(b)) => a.len().cmp(&b.len()).then_with(|| {
                a.iter()
                    .zip(b)
                    .map(|(a, b)| a.compare(b))
                    .find(|order| *order != Ordering::Equal)
                    .unwrap_or(Ordering::Equal)
            }),
            (Self::Object(a), Self::Object(b)) => a.len().cmp(&b.len()).then_with(|| {
                a.iter()
                    .zip(b)
                    .map(|((ak, av), (bk, bv))| ak.cmp(bk).then_with(|| av.compare(bv)))
                    .find(|order| *order != Ordering::Equal)
                    .unwrap_or(Ordering::Equal)
            }),
            _ => unreachable!("matching node ranks"),
        }
    }
}

impl PartialEq for Jsonb {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Jsonb {}
impl PartialOrd for Jsonb {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Jsonb {
    fn cmp(&self, other: &Self) -> Ordering {
        // At the root PostgreSQL wraps a scalar in a one-element raw-scalar
        // array. Its historical count comparison overrides scalar ordering
        // only for an empty ordinary array. Nested arrays have no such wrapper.
        match (&self.root, &other.root) {
            (Node::Array(items), other) if items.is_empty() && other.rank() < 16 => Ordering::Less,
            (other, Node::Array(items)) if items.is_empty() && other.rank() < 16 => {
                Ordering::Greater
            }
            _ => self.root.compare(&other.root),
        }
    }
}

fn unsupported_limit(message: &'static str) -> SqlError {
    SqlError::new("0A000", message)
}
fn depth_limit() -> SqlError {
    SqlError::new("54001", "JSON nesting depth limit exceeded")
}
fn unicode_error(detail: &'static str) -> SqlError {
    SqlError::new("22P02", "invalid input syntax for type json").detail(detail)
}
fn low_surrogate() -> SqlError {
    unicode_error("Unicode low surrogate must follow a high surrogate.")
}

enum Token {
    End,
    String(String),
    Number(usize, usize),
    Null,
    Bool(bool),
    Object,
    ObjectEnd,
    Array,
    ArrayEnd,
    Colon,
    Comma,
}
struct Parser<'a> {
    text: &'a str,
    pos: usize,
    token: Token,
    charged: usize,
}
impl Parser<'_> {
    fn byte(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }
    fn syntax(&self) -> SqlError {
        // Reuse the existing JSON grammar's primary message and detail. Strict
        // Unicode decoding happens during lookahead before grammar checks, as
        // PostgreSQL's need_escapes lexer does, preserving error precedence.
        super::json::validate(self.text)
            .err()
            .unwrap_or_else(|| SqlError::new("XX000", "JSONB parser disagrees with JSON grammar"))
    }
    fn charge(&mut self, bytes: usize) -> Result<()> {
        self.charged = self.charged.saturating_add(bytes);
        if self.charged > MAX_BYTES {
            return Err(unsupported_limit(
                "JSONB memory/output budget exceeded (33554432 bytes)",
            ));
        }
        Ok(())
    }
    fn digits(&mut self) -> bool {
        let start = self.pos;
        while self.byte().is_some_and(|b| b.is_ascii_digit()) {
            self.pos += 1;
        }
        self.pos != start
    }
    fn word(&mut self) {
        while self
            .byte()
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b >= 128)
        {
            self.pos += 1;
        }
    }
    fn next(&mut self) -> Result<()> {
        while self
            .byte()
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
        {
            self.pos += 1;
        }
        let start = self.pos;
        self.token = match self.byte() {
            None => Token::End,
            Some(b'"') => Token::String(self.string()?),
            Some(b'{' | b'}' | b'[' | b']' | b':' | b',') => {
                let byte = self.byte().expect("checked byte");
                self.pos += 1;
                match byte {
                    b'{' => Token::Object,
                    b'}' => Token::ObjectEnd,
                    b'[' => Token::Array,
                    b']' => Token::ArrayEnd,
                    b':' => Token::Colon,
                    _ => Token::Comma,
                }
            }
            Some(b'-' | b'0'..=b'9') => {
                if self.byte() == Some(b'-') {
                    self.pos += 1;
                }
                let mut valid = if self.byte() == Some(b'0') {
                    self.pos += 1;
                    true
                } else {
                    self.digits()
                };
                if self.byte() == Some(b'.') {
                    self.pos += 1;
                    valid &= self.digits();
                }
                if matches!(self.byte(), Some(b'e' | b'E')) {
                    self.pos += 1;
                    if matches!(self.byte(), Some(b'+' | b'-')) {
                        self.pos += 1;
                    }
                    valid &= self.digits();
                }
                let end = self.pos;
                self.word();
                if !valid || self.pos != end {
                    return Err(self.syntax());
                }
                Token::Number(start, end)
            }
            Some(_) => {
                self.word();
                match &self.text[start..self.pos] {
                    "true" => Token::Bool(true),
                    "false" => Token::Bool(false),
                    "null" => Token::Null,
                    _ => return Err(self.syntax()),
                }
            }
        };
        Ok(())
    }
    fn hex(&mut self) -> Result<u16> {
        let mut value = 0u16;
        for _ in 0..4 {
            let byte = self.byte().ok_or_else(|| self.syntax())?;
            let digit = (byte as char).to_digit(16).ok_or_else(|| self.syntax())?;
            value = value * 16 + digit as u16;
            self.pos += 1;
        }
        Ok(value)
    }
    fn string(&mut self) -> Result<String> {
        self.pos += 1;
        let mut result = String::new();
        let mut high = None;
        loop {
            let byte = self.byte().ok_or_else(|| self.syntax())?;
            if byte == b'"' {
                self.pos += 1;
                if high.is_some() {
                    return Err(low_surrogate());
                }
                break;
            }
            if byte < 32 {
                return Err(self.syntax());
            }
            if byte != b'\\' {
                if high.is_some() {
                    return Err(low_surrogate());
                }
                let ch = self.text[self.pos..].chars().next().expect("byte exists");
                result.push(ch);
                self.pos += ch.len_utf8();
                continue;
            }
            self.pos += 1;
            let escape = self.byte().ok_or_else(|| self.syntax())?;
            self.pos += 1;
            if escape == b'u' {
                let code = self.hex()?;
                if (0xd800..=0xdbff).contains(&code) {
                    if high.is_some() {
                        return Err(unicode_error(
                            "Unicode high surrogate must not follow a high surrogate.",
                        ));
                    }
                    high = Some(code);
                    continue;
                }
                let code = if (0xdc00..=0xdfff).contains(&code) {
                    let first = high.take().ok_or_else(low_surrogate)?;
                    0x10000 + ((first as u32 - 0xd800) << 10) + code as u32 - 0xdc00
                } else {
                    if high.is_some() {
                        return Err(low_surrogate());
                    }
                    code as u32
                };
                if code == 0 {
                    return Err(
                        SqlError::new("22P05", "unsupported Unicode escape sequence")
                            .detail("\\u0000 cannot be converted to text."),
                    );
                }
                result.push(char::from_u32(code).expect("validated Unicode scalar"));
            } else {
                if high.is_some() {
                    return Err(low_surrogate());
                }
                result.push(match escape {
                    b'"' => '"',
                    b'\\' => '\\',
                    b'/' => '/',
                    b'b' => '\u{8}',
                    b'f' => '\u{c}',
                    b'n' => '\n',
                    b'r' => '\r',
                    b't' => '\t',
                    _ => return Err(self.syntax()),
                });
            }
        }
        self.charge(
            result
                .capacity()
                .saturating_add(quoted_len(&result))
                .saturating_add(2 * std::mem::size_of::<String>()),
        )?;
        Ok(result)
    }
    fn value(&mut self, depth: usize) -> Result<Node> {
        self.charge(2 * std::mem::size_of::<Node>() + 4)?;
        let token = std::mem::replace(&mut self.token, Token::End);
        match token {
            Token::String(value) => {
                self.next()?;
                Ok(Node::String(value))
            }
            Token::Null => {
                self.next()?;
                Ok(Node::Null)
            }
            Token::Bool(value) => {
                self.next()?;
                Ok(Node::Bool(value))
            }
            Token::Number(start, end) => {
                self.next()?;
                let number = Number::input(&self.text[start..end])?;
                self.charge(
                    number
                        .digits
                        .capacity()
                        .saturating_add(number.rendered_len()),
                )?;
                Ok(Node::Number(number))
            }
            Token::Array => {
                if depth == MAX_DEPTH {
                    return Err(depth_limit());
                }
                self.next()?;
                let mut values = Vec::new();
                if !matches!(self.token, Token::ArrayEnd) {
                    loop {
                        values.push(self.value(depth + 1)?);
                        if matches!(self.token, Token::ArrayEnd) {
                            break;
                        }
                        if !matches!(self.token, Token::Comma) {
                            return Err(self.syntax());
                        }
                        self.next()?;
                    }
                }
                self.next()?;
                Ok(Node::Array(values))
            }
            Token::Object => {
                if depth == MAX_DEPTH {
                    return Err(depth_limit());
                }
                self.next()?;
                let mut pairs = Vec::new();
                if !matches!(self.token, Token::ObjectEnd) {
                    loop {
                        let Token::String(key) = std::mem::replace(&mut self.token, Token::End)
                        else {
                            return Err(self.syntax());
                        };
                        self.next()?;
                        if !matches!(self.token, Token::Colon) {
                            return Err(self.syntax());
                        }
                        self.next()?;
                        pairs.push((key, self.value(depth + 1)?));
                        if matches!(self.token, Token::ObjectEnd) {
                            break;
                        }
                        if !matches!(self.token, Token::Comma) {
                            return Err(self.syntax());
                        }
                        self.next()?;
                    }
                }
                self.next()?;
                // Stable sorting after reversal keeps the last occurrence of
                // each decoded key, including differently escaped spellings.
                pairs.reverse();
                pairs.sort_by(|a, b| key_order(&a.0, &b.0));
                pairs.dedup_by(|a, b| a.0 == b.0);
                Ok(Node::Object(pairs))
            }
            _ => Err(self.syntax()),
        }
    }
}

pub fn input(text: &str) -> Result<Jsonb> {
    parse(text, MAX_INPUT)
}

fn parse(text: &str, input_limit: usize) -> Result<Jsonb> {
    if text.len() > input_limit {
        return Err(unsupported_limit("JSONB input size limit exceeded"));
    }
    let mut parser = Parser {
        text,
        pos: 0,
        token: Token::End,
        charged: 0,
    };
    parser.next()?;
    let root = parser.value(0)?;
    if !matches!(parser.token, Token::End) {
        return Err(parser.syntax());
    }
    super::json::validate(text)?;
    let value = Jsonb { root };
    if !valid(&value) {
        return Err(unsupported_limit(
            "JSONB memory/output budget exceeded (33554432 bytes)",
        ));
    }
    Ok(value)
}

fn quoted_len(text: &str) -> usize {
    text.bytes()
        .map(|byte| match byte {
            b'"' | b'\\' | b'\x08' | b'\x0c' | b'\n' | b'\r' | b'\t' => 2,
            0..=31 => 6,
            _ => 1,
        })
        .fold(2usize, usize::saturating_add)
}
fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch < ' ' => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
}
fn write_node(node: &Node, out: &mut String) {
    match node {
        Node::Null => out.push_str("null"),
        Node::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Node::String(value) => write_string(value, out),
        Node::Number(value) => value.write(out),
        Node::Array(values) => {
            out.push('[');
            for (index, value) in values.iter().enumerate() {
                if index != 0 {
                    out.push_str(", ");
                }
                write_node(value, out);
            }
            out.push(']');
        }
        Node::Object(pairs) => {
            out.push('{');
            for (index, (key, value)) in pairs.iter().enumerate() {
                if index != 0 {
                    out.push_str(", ");
                }
                write_string(key, out);
                out.push_str(": ");
                write_node(value, out);
            }
            out.push('}');
        }
    }
}
pub fn output(value: &Jsonb) -> String {
    let mut result = String::with_capacity(rendered_len(&value.root, 0));
    write_node(&value.root, &mut result);
    result
}

fn rendered_len(node: &Node, depth: usize) -> usize {
    if depth > MAX_DEPTH {
        return usize::MAX;
    }
    match node {
        Node::Null => 4,
        Node::Bool(false) => 5,
        Node::Bool(true) => 4,
        Node::String(value) => quoted_len(value),
        Node::Number(value) => value.rendered_len(),
        Node::Array(values) => values
            .iter()
            .map(|value| rendered_len(value, depth + 1))
            .fold(
                2usize.saturating_add(values.len().saturating_sub(1).saturating_mul(2)),
                usize::saturating_add,
            ),
        Node::Object(pairs) => pairs
            .iter()
            .map(|(key, value)| {
                quoted_len(key)
                    .saturating_add(2)
                    .saturating_add(rendered_len(value, depth + 1))
            })
            .fold(
                2usize.saturating_add(pairs.len().saturating_sub(1).saturating_mul(2)),
                usize::saturating_add,
            ),
    }
}
fn node_heap(node: &Node, depth: usize) -> usize {
    if depth > MAX_DEPTH {
        return usize::MAX;
    }
    match node {
        Node::String(value) => value.capacity(),
        Node::Number(value) => value.digits.capacity(),
        Node::Array(values) => values.iter().map(|value| node_heap(value, depth + 1)).fold(
            values
                .capacity()
                .saturating_mul(std::mem::size_of::<Node>()),
            usize::saturating_add,
        ),
        Node::Object(pairs) => pairs
            .iter()
            .map(|(key, value)| key.capacity().saturating_add(node_heap(value, depth + 1)))
            .fold(
                pairs
                    .capacity()
                    .saturating_mul(std::mem::size_of::<(String, Node)>()),
                usize::saturating_add,
            ),
        _ => 0,
    }
}
pub fn heap_bytes(value: &Jsonb) -> usize {
    std::mem::size_of::<Jsonb>().saturating_add(node_heap(&value.root, 0))
}
pub fn bytes(value: &Jsonb) -> usize {
    heap_bytes(value).saturating_add(rendered_len(&value.root, 0))
}
pub fn valid(value: &Jsonb) -> bool {
    fn node_valid(node: &Node, depth: usize) -> bool {
        match node {
            Node::Null | Node::Bool(_) => true,
            Node::String(value) => !value.contains('\0'),
            Node::Number(value) => value.valid(),
            Node::Array(values) => {
                depth < MAX_DEPTH && values.iter().all(|value| node_valid(value, depth + 1))
            }
            Node::Object(pairs) => {
                depth < MAX_DEPTH
                    && pairs
                        .windows(2)
                        .all(|pair| key_order(&pair[0].0, &pair[1].0) == Ordering::Less)
                    && pairs
                        .iter()
                        .all(|(key, value)| !key.contains('\0') && node_valid(value, depth + 1))
            }
        }
    }
    node_valid(&value.root, 0) && bytes(value) <= MAX_BYTES
}

impl Serialize for Jsonb {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        if !valid(self) {
            return Err(serde::ser::Error::custom("invalid stored JSONB"));
        }
        serializer.serialize_str(&output(self))
    }
}
impl<'de> Deserialize<'de> for Jsonb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let value = parse(&text, MAX_BYTES).map_err(|error| {
            serde::de::Error::custom(format!("invalid stored JSONB: {}", error.message))
        })?;
        if output(&value) != text {
            return Err(serde::de::Error::custom("noncanonical stored JSONB"));
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_decimal_normalization_preserves_scale_without_float_conversion() {
        for (source, rendered) in [
            ("1.00", "1.00"),
            ("-0.00", "0.00"),
            ("100.00", "100.00"),
            ("1.2300e2", "123.00"),
            ("1.23e-2", "0.0123"),
            ("1.2e3", "1200"),
            ("0e1000000000", "0"),
            ("-0.000e-3", "0.000000"),
            ("9007199254740993", "9007199254740993"),
        ] {
            let value = input(source).unwrap();
            assert!(valid(&value));
            assert_eq!(output(&value), rendered);
            assert!(bytes(&value) >= heap_bytes(&value) + rendered.len());
        }
        assert_eq!(input("1.00").unwrap(), input("1").unwrap());
        assert_eq!(input("-0.00").unwrap(), input("0").unwrap());
        assert!(input("9007199254740993").unwrap() > input("9007199254740992").unwrap());
        assert!(input("-1.001").unwrap() < input("-1.0001").unwrap());
        assert_eq!(output(&input("1e131071").unwrap()).len(), 131072);
        assert_eq!(output(&input("1e-16383").unwrap()).len(), 16385);
        for source in [
            "1e131072",
            "1e-16384",
            "0e-16384",
            "0e1073741824",
            "1e9999999999",
        ] {
            assert_eq!(input(source).unwrap_err().code, "22003", "{source}");
        }
    }

    #[test]
    fn object_keys_and_unicode_are_canonical_and_strict() {
        let value = input(r#"{"long":1,"é":2,"a":3,"\u0061":4,"aa":5}"#).unwrap();
        assert_eq!(output(&value), r#"{"a": 4, "aa": 5, "é": 2, "long": 1}"#);
        assert_eq!(
            output(&input(r#"["\ud83d\ude00","\b\f\n\r\t\u0001","\/", "\\"]"#).unwrap()),
            "[\"😀\", \"\\b\\f\\n\\r\\t\\u0001\", \"/\", \"\\\\\"]"
        );
        assert_eq!(input(r#""\u0000""#).unwrap_err().code, "22P05");
        for source in [
            r#""\ud800""#,
            r#""\udc00""#,
            r#""\ud800x""#,
            r#""\ud800\ud800""#,
        ] {
            assert_eq!(input(source).unwrap_err().code, "22P02");
        }
        assert_eq!(input(r#"["\u0000",]"#).unwrap_err().code, "22P05");
        assert_eq!(input(r#"{"x" "\u0000"}"#).unwrap_err().code, "22P05");
        assert_eq!(
            input(r#"[1e9999999999,"\u0000"]"#).unwrap_err().code,
            "22003"
        );
    }

    #[test]
    fn container_order_keeps_root_empty_array_anomaly_local() {
        let order = ["[]", "null", "\"a\"", "1", "false", "true", "[null]", "{}"];
        for pair in order.windows(2) {
            assert!(
                input(pair[0]).unwrap() < input(pair[1]).unwrap(),
                "{pair:?}"
            );
        }
        assert!(input("[[]]").unwrap() > input("[null]").unwrap());
        assert!(input("[2]").unwrap() < input("[1, 0]").unwrap());
        assert!(input(r#"{"b":1}"#).unwrap() < input(r#"{"a":0,"z":0}"#).unwrap());
        assert_eq!(
            input(r#"{"a":1,"b":2}"#).unwrap(),
            input(r#"{"b":2.0,"a":1.00}"#).unwrap()
        );
    }

    #[test]
    fn canonical_string_storage_handles_full_depth_and_expanded_numbers() {
        let deep = format!("{}0{}", "[".repeat(128), "]".repeat(128));
        let value = input(&deep).unwrap();
        let stored = serde_json::to_vec(&value).unwrap();
        let recovered: Jsonb = serde_json::from_slice(&stored).unwrap();
        assert_eq!(recovered, value);
        let large = format!("[{}]", ["1e131071"; 9].join(","));
        let value = input(&large).unwrap();
        assert!(output(&value).len() > MAX_INPUT);
        let recovered: Jsonb =
            serde_json::from_slice(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(recovered, value);
        for invalid in [
            " {\"a\": 1}",
            "{\"a\":1}",
            "{\"a\": 1, \"a\": 2}",
            "1e2",
            "-0",
            r#""\u0000""#,
        ] {
            assert!(
                serde_json::from_str::<Jsonb>(&serde_json::to_string(invalid).unwrap()).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn capacity_limits_and_corrupt_internal_numbers_are_explicit() {
        assert_eq!(input(&" ".repeat(MAX_INPUT + 1)).unwrap_err().code, "0A000");
        let too_deep = format!("{}0{}", "[".repeat(129), "]".repeat(129));
        assert_eq!(input(&too_deep).unwrap_err().code, "54001");
        let expanded = format!("[{}]", vec!["1e131071"; 260].join(","));
        assert_eq!(input(&expanded).unwrap_err().code, "0A000");
        for number in [
            Number {
                negative: true,
                digits: String::new(),
                point: 0,
                scale: 0,
            },
            Number {
                negative: false,
                digits: "01".into(),
                point: 1,
                scale: 0,
            },
            Number {
                negative: false,
                digits: "1".into(),
                point: 131073,
                scale: 0,
            },
            Number {
                negative: false,
                digits: "12".into(),
                point: 1,
                scale: 0,
            },
        ] {
            let corrupt = Jsonb {
                root: Node::Number(number),
            };
            assert!(!valid(&corrupt));
            assert!(serde_json::to_string(&corrupt).is_err());
        }
    }
}
