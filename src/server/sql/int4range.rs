pub(super) mod multirange;
use super::types::*;
use std::cmp::Ordering;

pub(super) const MAX_INPUT: usize = 64 * 1024;
const EMPTY: u8 = 1;
const LOWER_INCLUSIVE: u8 = 2;
const UPPER_INCLUSIVE: u8 = 4;
const LOWER_INFINITE: u8 = 8;
const UPPER_INFINITE: u8 = 16;

// Finite bounds are canonical [lower, upper); missing bounds are infinities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Int4Range(Option<(Option<i32>, Option<i32>)>);

impl TryFrom<String> for Int4Range {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        let parsed = input(&value).map_err(|error| error.message)?;
        if parsed.output() != value {
            return Err("noncanonical stored int4range".into());
        }
        Ok(parsed)
    }
}
impl From<Int4Range> for String {
    fn from(value: Int4Range) -> Self {
        value.output()
    }
}
impl Ord for Int4Range {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.0, other.0) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (Some((a, b)), Some((c, d))) => a.cmp(&c).then_with(|| match (b, d) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(b), Some(d)) => b.cmp(&d),
            }),
        }
    }
}
impl PartialOrd for Int4Range {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
pub(super) fn canonical(
    mut lower: Option<i32>,
    mut upper: Option<i32>,
    lower_inclusive: bool,
    upper_inclusive: bool,
) -> Result<Int4Range> {
    if let (Some(lower), Some(upper)) = (lower, upper) {
        if lower > upper {
            return Err(SqlError::new(
                "22000",
                "range lower bound must be less than or equal to range upper bound",
            ));
        }
        if lower == upper && !(lower_inclusive && upper_inclusive) {
            return Ok(Int4Range(None));
        }
    }
    let increment = |value: i32| {
        value
            .checked_add(1)
            .ok_or_else(|| SqlError::new("22003", "integer out of range"))
    };
    if !lower_inclusive {
        lower = lower.map(increment).transpose()?;
    }
    if upper_inclusive {
        upper = upper.map(increment).transpose()?;
    }
    if matches!((lower, upper), (Some(a), Some(b)) if a == b) {
        return Ok(Int4Range(None));
    }
    Ok(Int4Range(Some((lower, upper))))
}
fn whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}
fn malformed(original: &str, detail: &'static str) -> SqlError {
    SqlError::new("22P02", format!("malformed range literal: \"{original}\"")).detail(detail)
}
fn bound(original: &str, position: &mut usize) -> Result<Option<String>> {
    let bytes = original.as_bytes();
    if matches!(bytes.get(*position), Some(b',' | b')' | b']')) {
        return Ok(None);
    }
    let mut value = Vec::new();
    let mut quoted = false;
    loop {
        let byte = bytes.get(*position).copied().unwrap_or(0);
        if !quoted && matches!(byte, b',' | b')' | b']') {
            break;
        }
        *position += 1;
        match byte {
            0 => return Err(malformed(original, "Unexpected end of input.")),
            b'\\' => {
                let byte = bytes.get(*position).copied().unwrap_or(0);
                if byte == 0 {
                    return Err(malformed(original, "Unexpected end of input."));
                }
                value.push(byte);
                *position += 1;
            }
            b'"' if !quoted => quoted = true,
            b'"' if bytes.get(*position) == Some(&b'"') => {
                value.push(b'"');
                *position += 1;
            }
            b'"' => quoted = false,
            byte => value.push(byte),
        }
    }
    // Escapes only remove ASCII delimiters from an already UTF-8 string.
    let value = String::from_utf8(value)
        .map_err(|_| SqlError::new("22021", "invalid byte sequence for encoding UTF8"))?;
    Ok(Some(value))
}

pub(super) struct Parsed {
    pub lower: Option<String>,
    pub upper: Option<String>,
    pub lower_inclusive: bool,
    pub upper_inclusive: bool,
}

pub(super) fn parse(original: &str, limit: usize) -> Result<Option<Parsed>> {
    if original.len() > limit {
        return Err(SqlError::new("54000", "int4range input limit exceeded"));
    }
    let bytes = original.as_bytes();
    let mut position = 0;
    while bytes.get(position).is_some_and(|byte| whitespace(*byte)) {
        position += 1;
    }
    if bytes
        .get(position..position + 5)
        .is_some_and(|s| s.eq_ignore_ascii_case(b"empty"))
    {
        position += 5;
        if bytes[position..].iter().any(|byte| !whitespace(*byte)) {
            return Err(malformed(original, "Junk after \"empty\" key word."));
        }
        return Ok(None);
    }
    let lower_inclusive = match bytes.get(position) {
        Some(b'[') => true,
        Some(b'(') => false,
        _ => return Err(malformed(original, "Missing left parenthesis or bracket.")),
    };
    position += 1;
    let lower = bound(original, &mut position)?;
    if bytes.get(position) != Some(&b',') {
        return Err(malformed(original, "Missing comma after lower bound."));
    }
    position += 1;
    let upper = bound(original, &mut position)?;
    let upper_inclusive = match bytes.get(position) {
        Some(b']') => true,
        Some(b')') => false,
        _ => return Err(malformed(original, "Too many commas.")),
    };
    position += 1;
    if bytes[position..].iter().any(|byte| !whitespace(*byte)) {
        return Err(malformed(
            original,
            "Junk after right parenthesis or bracket.",
        ));
    }
    Ok(Some(Parsed {
        lower,
        upper,
        lower_inclusive,
        upper_inclusive,
    }))
}

pub fn input(original: &str) -> Result<Int4Range> {
    let Some(Parsed {
        lower,
        upper,
        lower_inclusive,
        upper_inclusive,
    }) = parse(original, MAX_INPUT)?
    else {
        return Ok(Int4Range(None));
    };
    let parse = |text: String| super::integer::input(&text, Type::Int4).map(|v| v as i32);
    canonical(
        lower.map(parse).transpose()?,
        upper.map(parse).transpose()?,
        lower_inclusive,
        upper_inclusive,
    )
}

impl Int4Range {
    pub fn output(&self) -> String {
        match self.0 {
            None => "empty".into(),
            Some((lower, upper)) => format!(
                "{}{},{})",
                if lower.is_some() { '[' } else { '(' },
                lower.map(|v| v.to_string()).unwrap_or_default(),
                upper.map(|v| v.to_string()).unwrap_or_default()
            ),
        }
    }
    pub fn binary(&self) -> Vec<u8> {
        let Some((lower, upper)) = self.0 else {
            return vec![EMPTY];
        };
        let mut out = vec![
            if lower.is_some() {
                LOWER_INCLUSIVE
            } else {
                LOWER_INFINITE
            } | if upper.is_none() { UPPER_INFINITE } else { 0 },
        ];
        for bound in [lower, upper].into_iter().flatten() {
            out.extend_from_slice(&4_i32.to_be_bytes());
            out.extend_from_slice(&bound.to_be_bytes());
        }
        out
    }
    pub fn from_binary(bytes: &[u8]) -> Result<Self> {
        let insufficient = || SqlError::new("08P01", "insufficient data left in message");
        let flags = bytes
            .first()
            .copied()
            .ok_or_else(|| SqlError::new("08P01", "no data left in message"))?
            & 0x1f;
        let mut position = 1;
        let mut bound = |present: bool| -> Result<Option<i32>> {
            if !present {
                return Ok(None);
            }
            let length = bytes.get(position..position + 4).ok_or_else(insufficient)?;
            position += 4;
            let length = i32::from_be_bytes(length.try_into().unwrap());
            let length = usize::try_from(length).map_err(|_| insufficient())?;
            let end = position.checked_add(length).ok_or_else(insufficient)?;
            let data = bytes.get(position..end).ok_or_else(insufficient)?;
            position = end;
            // PostgreSQL's int4recv reads four bytes. Its enclosing range bound
            // length may include additional bytes; the outer message may not.
            let value = data.get(..4).ok_or_else(insufficient)?;
            Ok(Some(i32::from_be_bytes(value.try_into().unwrap())))
        };
        let lower = bound(flags & (EMPTY | LOWER_INFINITE) == 0)?;
        let upper = bound(flags & (EMPTY | UPPER_INFINITE) == 0)?;
        if position != bytes.len() {
            return Err(SqlError::new("08P01", "invalid message format"));
        }
        if flags & EMPTY != 0 {
            return Ok(Self(None));
        }
        canonical(
            lower,
            upper,
            flags & LOWER_INCLUSIVE != 0,
            flags & UPPER_INCLUSIVE != 0,
        )
    }
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if source == target
        || (source == Type::Int4Range && target == Type::Int4MultiRange)
        || matches!(target,Type::MultiRange(kind) if source==Type::Range(kind.range()))
    {
        return Ok(());
    }
    if !matches!(
        source,
        Type::Int4Range | Type::Range(_) | Type::MultiRange(_) | Type::AnyRange
    ) && !matches!(
        target,
        Type::Int4Range | Type::Range(_) | Type::MultiRange(_) | Type::AnyRange
    ) {
        return Ok(());
    }
    if matches!(
        (source, target),
        (
            Type::Range(_) | Type::MultiRange(_),
            Type::Text | Type::Name
        ) | (
            Type::Unknown | Type::Text | Type::Name,
            Type::Range(_) | Type::MultiRange(_)
        ) | (Type::Int4Range, Type::Int4Range | Type::Text | Type::Name)
            | (Type::Unknown | Type::Text | Type::Name, Type::Int4Range)
            | (Type::AnyRange, Type::AnyRange | Type::Text | Type::Name)
            | (Type::Unknown, Type::AnyRange)
    ) {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!(
            "cannot cast type {} to {}",
            source.display_name(),
            target.display_name()
        ),
    ))
}
pub fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    validate_cast(source, target)?;
    if value == Value::Null {
        return Ok(value);
    }
    if source == Type::AnyRange && target == Type::AnyRange {
        return Ok(value);
    }
    match (value, target) {
        (_, Type::AnyRange) => Err(SqlError::new(
            "0A000",
            "cannot accept a value of type anyrange",
        )),
        (value @ Value::Range(_), Type::MultiRange(_)) => {
            super::ranges::multirange::union(vec![value], target)
        }
        (value @ Value::MultiRange(_), Type::MultiRange(_)) => Ok(value),
        (Value::Text(text), Type::MultiRange(kind)) => kind.input(&text, context),
        (Value::MultiRange(parts), _) => cast_context(
            Value::Text(super::ranges::multirange::output(&parts, context)),
            Type::Text,
            target,
            explicit,
            context,
        ),
        (Value::Range(value), Type::Range(_)) => Ok(Value::Range(value)),
        (Value::Text(value), Type::Range(kind)) => kind.input(&value, context),
        (Value::Range(value), _) => cast_context(
            Value::Text(value.output(context)),
            Type::Text,
            target,
            explicit,
            context,
        ),
        (Value::Int4Range(value), Type::Int4Range) => Ok(Value::Int4Range(value)),
        (Value::Text(value), Type::Int4Range) => Ok(Value::Int4Range(input(&value)?)),
        (Value::Int4Range(value), _) => cast_context(
            Value::Text(value.output()),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("XX000", "invalid int4range conversion")),
    }
}

impl Int4Range {
    pub(super) const EMPTY: Self = Self(None);

    pub(super) fn endpoints(self) -> Option<(Option<i32>, Option<i32>)> {
        self.0
    }

    pub(super) fn hash(self, seed: u64) -> u64 {
        use super::hash_functions::{int, rotate};
        let flags = self.binary()[0];
        let (lo, hi) = self.0.unwrap_or_default();
        let hash = |i: i32| int(i.into(), seed);
        rotate(int(flags.into(), seed) ^ lo.map_or(0, hash)) ^ hi.map_or(0, hash)
    }
}

pub(super) fn parse_parts<T>(
    input_text: &str,
    limit: usize,
    mut parse: impl FnMut(&str) -> Result<T>,
) -> Result<Vec<T>> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("malformed multirange literal: \"{input_text}\""),
        )
    };
    if input_text.len() > limit {
        return Err(SqlError::new("54000", "multirange input too long"));
    }
    let eof = || invalid().detail("Unexpected end of input.");
    let mut rest = input_text
        .trim_ascii()
        .strip_prefix('{')
        .ok_or_else(|| invalid().detail("Missing left brace."))?
        .trim_ascii_start();
    let mut parts = Vec::new();
    if !rest.starts_with('}') {
        loop {
            let end = if rest.starts_with(['[', '(']) {
                let mut quoted = false;
                let mut chars = rest.char_indices();
                loop {
                    match chars.next().ok_or_else(eof)? {
                        (_, '\\') => {
                            chars.next().ok_or_else(eof)?;
                        }
                        (_, '"') => quoted = !quoted,
                        (i, ']' | ')') if !quoted => break i + 1,
                        _ => {}
                    }
                }
            } else if rest
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("empty"))
            {
                5
            } else if rest.is_empty() {
                return Err(eof());
            } else {
                return Err(invalid().detail("Expected range start."));
            };
            parts.push(parse(&rest[..end])?);
            rest = rest[end..].trim_ascii_start();
            if rest.starts_with('}') {
                break;
            }
            if rest.is_empty() {
                return Err(eof());
            }
            rest = rest
                .strip_prefix(',')
                .ok_or_else(|| invalid().detail("Expected comma or end of multirange."))?
                .trim_ascii_start();
        }
    }
    if rest.len() != 1 {
        return Err(invalid().detail("Junk after closing right brace."));
    }
    Ok(parts)
}

fn normalize(mut parts: Vec<Int4Range>) -> Vec<Int4Range> {
    parts.retain(|r| r.0.is_some());
    parts.sort_unstable();
    let mut merged = Vec::<Int4Range>::new();
    for part in parts {
        let (lo, hi) = part.0.unwrap();
        if let Some(Int4Range(Some((_, end)))) = merged.last_mut() {
            if end.is_none() || lo <= *end {
                *end = match (*end, hi) {
                    (Some(x), Some(y)) => Some(x.max(y)),
                    _ => None,
                };
                continue;
            }
        }
        merged.push(part);
    }
    merged
}
// The private vector is always nonempty per component, sorted and separated
// by gaps. Lexicographic order then compares PostgreSQL range bounds.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Int4MultiRange(Vec<Int4Range>);

impl Int4MultiRange {
    pub(super) fn parse(text: &str) -> Result<Self> {
        Self::new(parse_parts(text, MAX_INPUT, input)?)
    }

    fn new(parts: Vec<Int4Range>) -> Result<Self> {
        let parts = normalize(parts);
        render(&parts)?;
        Ok(Self(parts))
    }

    pub fn parts(&self) -> &[Int4Range] {
        &self.0
    }
    pub(super) fn bytes(&self) -> usize {
        self.0.capacity() * std::mem::size_of::<Int4Range>()
    }
    pub(super) fn output(&self) -> String {
        render(&self.0).expect("validated multirange size")
    }
    pub(super) fn hash(&self, seed: u64) -> u64 {
        self.0
            .iter()
            .fold(1u64, |h, r| h.wrapping_mul(31).wrapping_add(r.hash(seed)))
    }
}
impl TryFrom<String> for Int4MultiRange {
    type Error = String;
    fn try_from(text: String) -> std::result::Result<Self, String> {
        let parsed = Self::parse(&text).map_err(|e| e.message)?;
        if parsed.output() != text {
            return Err("noncanonical stored int4multirange".into());
        }
        Ok(parsed)
    }
}
impl From<Int4MultiRange> for String {
    fn from(value: Int4MultiRange) -> Self {
        value.output()
    }
}

fn render(parts: &[Int4Range]) -> Result<String> {
    let text = format!(
        "{{{}}}",
        parts
            .iter()
            .map(Int4Range::output)
            .collect::<Vec<_>>()
            .join(",")
    );
    if text.len() > MAX_INPUT {
        return Err(SqlError::new("54000", "multirange output too long"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn int4multirange_storage_checks_canonical_text() {
        let value = Int4MultiRange::parse("{[10,12],[1,3),[3,5),empty}").unwrap();
        assert_eq!(value.output(), "{[1,5),[10,13)}");
        let stored = serde_json::to_string(&value).unwrap();
        assert_eq!(
            serde_json::from_str::<Int4MultiRange>(&stored).unwrap(),
            value
        );
        for text in [
            "{empty}",
            "{[1,2),[2,3)}",
            "{[1,3),[2,5)}",
            "{[4,5),[1,2)}",
            "{[1,2]}",
            "{[1,2)",
            "{[1,2147483647]}",
        ] {
            assert!(Int4MultiRange::try_from(text.to_owned()).is_err(), "{text}");
        }
        assert!(Int4MultiRange::try_from(" ".repeat(MAX_INPUT + 1)).is_err());
    }

    #[test]
    fn parsing_canonicalization_and_ordering() {
        for (text, expected) in [
            ("[1,5]", "[1,6)"),
            ("(1,5)", "[2,5)"),
            ("(1,2)", "empty"),
            ("[1,1]", "[1,2)"),
            ("(2147483647,2147483647]", "empty"),
            ("[,) ", "(,)"),
            ("(,5]", "(,6)"),
            ("[2,]", "[2,)"),
            (" EmPtY\t", "empty"),
            ("[\"1\"2,\"20\")", "[12,20)"),
            ("[\\1,\\5)", "[1,5)"),
            ("[0xA,1_1)", "[10,11)"),
            ("[-2147483648,2147483647)", "[-2147483648,2147483647)"),
        ] {
            assert_eq!(input(text).unwrap().output(), expected, "{text}");
        }
        for text in ["[2147483647,2147483647]", "(2147483647,)", "(,2147483647]"] {
            assert_eq!(input(text).unwrap_err().code, "22003", "{text}");
        }
        assert_eq!(input("[2,1)").unwrap_err().code, "22000");
        let ordered = [
            "empty",
            "(,-10)",
            "(,0)",
            "(,)",
            "[-2147483648,0)",
            "[0,1)",
            "[0,)",
            "[1,2)",
        ];
        for pair in ordered.windows(2) {
            assert!(input(pair[0]).unwrap() < input(pair[1]).unwrap());
        }
    }

    #[test]
    fn malformed_text_and_canonical_storage() {
        for (text, detail) in [
            ("x", "Missing left parenthesis or bracket."),
            ("emptyx", "Junk after \"empty\" key word."),
            ("[1]", "Missing comma after lower bound."),
            ("[1,2,3)", "Too many commas."),
            ("[1,2)x", "Junk after right parenthesis or bracket."),
            ("[1,2", "Unexpected end of input."),
            ("[1,\"2)", "Unexpected end of input."),
            ("[1,\\", "Unexpected end of input."),
        ] {
            let error = input(text).unwrap_err();
            assert_eq!(error.code, "22P02");
            assert_eq!(error.detail.as_deref(), Some(detail));
        }
        for text in ["[ ,2)", "[\"\",2)", "[\"a\",2)", "[\"1\"\"\",2)"] {
            assert_eq!(input(text).unwrap_err().code, "22P02");
        }
        for text in ["empty", "(,)", "[1,2)", "[-2147483648,2147483647)"] {
            let value = input(text).unwrap();
            assert_eq!(
                serde_json::from_str::<Int4Range>(&serde_json::to_string(&value).unwrap()).unwrap(),
                value
            );
        }
        for text in ["EMPTY", "[1,1]", "[1,1)", "[1,2]", "[,]", " [1,2)"] {
            assert!(
                serde_json::from_str::<Int4Range>(&serde_json::to_string(text).unwrap()).is_err(),
                "{text}"
            );
        }
        assert_eq!(input(&" ".repeat(MAX_INPUT + 1)).unwrap_err().code, "54000");
    }

    #[test]
    fn binary_canonicalization_bounds_and_flags() {
        for text in [
            "empty",
            "(,)",
            "[1,2)",
            "(,2)",
            "[1,)",
            "[-2147483648,2147483647)",
        ] {
            let value = input(text).unwrap();
            assert_eq!(Int4Range::from_binary(&value.binary()).unwrap(), value);
        }
        assert_eq!(Int4Range::from_binary(&[255]).unwrap().output(), "empty");
        assert_eq!(Int4Range::from_binary(&[0x1e]).unwrap().output(), "(,)");
        assert_eq!(
            Int4Range::from_binary(&[0x96, 0, 0, 0, 4, 0, 0, 0, 1])
                .unwrap()
                .output(),
            "[1,)"
        );
        for bytes in [
            vec![],
            vec![0],
            vec![0, 255, 255, 255, 255],
            vec![0, 0, 0, 0, 3, 0, 0, 0],
            vec![0, 0, 0, 0, 4, 0],
        ] {
            assert_eq!(Int4Range::from_binary(&bytes).unwrap_err().code, "08P01");
        }
        assert_eq!(
            Int4Range::from_binary(&[1, 0]).unwrap_err().message,
            "invalid message format"
        );
        assert_eq!(
            Int4Range::from_binary(&[0x12, 0, 0, 0, 5, 0, 0, 0, 1, 99])
                .unwrap()
                .output(),
            "[1,)"
        );
    }

    #[test]
    fn anyrange_pseudo_columns_fail_creation_and_recovery() {
        use crate::sql::{Catalog, run};
        let mut catalog = Catalog::default();
        assert_eq!(
            run("CREATE TABLE invalid(v anyrange)", &mut catalog)
                .err()
                .unwrap()
                .code,
            "42P16"
        );
        for sql in [
            "SELECT range_in('empty',23,-1)",
            "SELECT range_in('empty',3904,-1) = range_in('empty',3904,-1)",
            "SELECT DISTINCT range_in('empty',3904,-1)",
            "SELECT range_in('empty',3904,-1) ORDER BY 1",
        ] {
            assert_eq!(run(sql, &mut catalog).err().unwrap().code, "0A000", "{sql}");
        }
        run("CREATE TABLE ranges(v int4range)", &mut catalog).unwrap();
        let mut stored = serde_json::to_value(&catalog).unwrap();
        fn corrupt(value: &mut serde_json::Value) {
            match value {
                serde_json::Value::Object(fields) => {
                    if fields.get("ty") == Some(&serde_json::Value::String("Int4Range".into())) {
                        fields.insert("ty".into(), serde_json::Value::String("AnyRange".into()));
                    }
                    for field in fields.values_mut() {
                        corrupt(field);
                    }
                }
                serde_json::Value::Array(values) => {
                    for value in values {
                        corrupt(value);
                    }
                }
                _ => {}
            }
        }
        corrupt(&mut stored);
        let restored: Catalog = serde_json::from_value(stored).unwrap();
        assert!(restored.validate().is_err());
    }
}
