mod address;
pub(super) mod edit;
pub(super) mod matching;
mod rank;
pub(super) mod search;
mod words;
use super::types::*;
use std::cmp::Ordering;
use std::collections::BTreeMap;

const MAX_INPUT: usize = 64 * 1024;
const MAX_LEXEMES: usize = 4096;
const MAX_POSITIONS: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TsVector(Vec<Lexeme>);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Lexeme {
    word: String,
    positions: Vec<(u16, u8)>,
}

impl TryFrom<String> for TsVector {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        let parsed = input(&value).map_err(|e| e.message)?;
        if parsed.output() != value {
            return Err("noncanonical stored tsvector".into());
        }
        Ok(parsed)
    }
}
impl From<TsVector> for String {
    fn from(value: TsVector) -> String {
        value.output()
    }
}

fn capacity() -> SqlError {
    SqlError::new("54001", "tsvector value limit exceeded")
}
fn space(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r')
}

pub fn input(original: &str) -> Result<TsVector> {
    if original.len() > MAX_INPUT {
        return Err(capacity());
    }
    let syntax = || SqlError::new("42601", format!("syntax error in tsvector: \"{original}\""));
    if original.contains('\0') {
        return Err(syntax());
    }
    let chars: Vec<char> = original.chars().collect();
    let mut i = 0;
    let mut entries = BTreeMap::<String, Vec<(u16, u8)>>::new();
    while i < chars.len() {
        if space(chars[i]) {
            i += 1;
            continue;
        }
        let mut word = String::new();
        let quoted = chars[i] == '\'';
        if quoted {
            i += 1;
        }
        loop {
            let Some(&c) = chars.get(i) else {
                if quoted {
                    return Err(syntax());
                }
                break;
            };
            if c == '\\' {
                i += 1;
                let escaped = chars.get(i).ok_or_else(|| {
                    SqlError::new(
                        "42601",
                        format!("there is no escaped character: \"{original}\""),
                    )
                })?;
                word.push(*escaped);
                i += 1;
            } else if quoted && c == '\'' {
                i += 1;
                if chars.get(i) == Some(&'\'') {
                    word.push('\'');
                    i += 1;
                } else {
                    break;
                }
            } else if !quoted && (space(c) || (c == ':' && !word.is_empty())) {
                break;
            } else {
                word.push(c);
                i += 1;
            }
        }
        if word.is_empty() {
            return Err(syntax());
        }
        if word.len() > 2047 {
            return Err(SqlError::new(
                "54000",
                format!("word is too long ({} bytes, max 2047 bytes)", word.len()),
            ));
        }
        let positions = entries.entry(word).or_default();
        if chars.get(i) == Some(&':') {
            i += 1;
            loop {
                let start = i;
                let mut position = 0u32;
                while chars.get(i).is_some_and(char::is_ascii_digit) {
                    position = position
                        .checked_mul(10)
                        .and_then(|n| n.checked_add(chars[i] as u32 - '0' as u32))
                        .filter(|n| *n <= i32::MAX as u32)
                        .ok_or_else(capacity)?;
                    i += 1;
                }
                if start == i {
                    return Err(syntax());
                }
                if position == 0 {
                    return Err(SqlError::new(
                        "42601",
                        format!("wrong position info in tsvector: \"{original}\""),
                    ));
                }
                let mut weight = 0;
                while let Some(&c) = chars.get(i) {
                    let next = match c {
                        'A' | 'a' | '*' => 3,
                        'B' | 'b' => 2,
                        'C' | 'c' => 1,
                        'D' | 'd' => 0,
                        c if c.is_ascii_digit() => {
                            i += 1;
                            continue;
                        }
                        ',' => break,
                        c if space(c) => break,
                        _ => return Err(syntax()),
                    };
                    if weight != 0 {
                        return Err(syntax());
                    }
                    weight = next;
                    i += 1;
                }
                positions.push((position.min(16383) as u16, weight));
                if chars.get(i) != Some(&',') {
                    break;
                }
                i += 1;
            }
        }
        if entries.len() > MAX_LEXEMES {
            return Err(capacity());
        }
    }
    let mut lexemes = Vec::with_capacity(entries.len());
    for (word, mut positions) in entries {
        positions.sort_by_key(|p| p.0);
        let mut normalized: Vec<(u16, u8)> = Vec::new();
        for (position, weight) in positions {
            if let Some(last) = normalized.last_mut().filter(|last| last.0 == position) {
                last.1 = last.1.max(weight);
            } else {
                let first = normalized.is_empty();
                normalized.push((position, weight));
                // uniquePos stops on a newly retained maximum position or the
                // 256th distinct position, before processing later duplicates.
                if !first && (normalized.len() == MAX_POSITIONS || position == 16383) {
                    break;
                }
            }
        }
        lexemes.push(Lexeme {
            word,
            positions: normalized,
        });
    }
    let value = TsVector(lexemes);
    if value.output().len() > MAX_INPUT {
        return Err(capacity());
    }
    Ok(value)
}

impl TsVector {
    pub(super) fn lexemes(&self) -> impl ExactSizeIterator<Item = &str> {
        self.0.iter().map(|entry| entry.word.as_str())
    }

    pub fn output(&self) -> String {
        self.0
            .iter()
            .map(|lexeme| {
                let mut text = format!(
                    "'{}'",
                    lexeme.word.replace('\\', "\\\\").replace('\'', "''")
                );
                for (i, (position, weight)) in lexeme.positions.iter().enumerate() {
                    text.push(if i == 0 { ':' } else { ',' });
                    text.push_str(&position.to_string());
                    if *weight != 0 {
                        text.push(['D', 'C', 'B', 'A'][*weight as usize]);
                    }
                }
                text
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
    pub fn bytes(&self) -> usize {
        24 + self
            .0
            .iter()
            .map(|l| {
                std::mem::size_of::<Lexeme>()
                    + l.word.len()
                    + l.positions.len() * std::mem::size_of::<(u16, u8)>()
            })
            .sum::<usize>()
    }
    pub fn valid(&self) -> bool {
        input(&self.output()).is_ok_and(|value| value == *self)
    }
    pub fn binary(&self) -> Vec<u8> {
        let mut out = (self.0.len() as u32).to_be_bytes().to_vec();
        for lexeme in &self.0 {
            out.extend_from_slice(lexeme.word.as_bytes());
            out.push(0);
            out.extend_from_slice(&(lexeme.positions.len() as u16).to_be_bytes());
            for (position, weight) in &lexeme.positions {
                out.extend_from_slice(&(position | ((*weight as u16) << 14)).to_be_bytes());
            }
        }
        out
    }
    // PostgreSQL comparison starts with its packed datum size, not lexical text.
    fn packed_size(&self) -> usize {
        let mut data = 0;
        for l in &self.0 {
            data += l.word.len();
            if !l.positions.is_empty() {
                data = (data + 1) & !1;
                data += 2 + 2 * l.positions.len();
            }
        }
        8 + 4 * self.0.len() + data
    }
}
impl PartialOrd for TsVector {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for TsVector {
    fn cmp(&self, other: &Self) -> Ordering {
        let head = self
            .packed_size()
            .cmp(&other.packed_size())
            .then(self.0.len().cmp(&other.0.len()));
        if head != Ordering::Equal {
            return head;
        }
        for (a, b) in self.0.iter().zip(&other.0) {
            let order = a
                .positions
                .is_empty()
                .cmp(&b.positions.is_empty())
                .then(a.word.cmp(&b.word))
                .then(b.positions.len().cmp(&a.positions.len()));
            if order != Ordering::Equal {
                return order;
            }
            for (a, b) in a.positions.iter().zip(&b.positions) {
                let order = b.cmp(a);
                if order != Ordering::Equal {
                    return order;
                }
            }
        }
        Ordering::Equal
    }
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if !matches!(source, Type::TsVector | Type::TsQuery)
        && !matches!(target, Type::TsVector | Type::TsQuery)
    {
        return Ok(());
    }
    if matches!(
        (source, target),
        (Type::TsVector, Type::TsVector | Type::Text | Type::Name)
            | (Type::TsQuery, Type::TsQuery | Type::Text | Type::Name)
            | (
                Type::Unknown | Type::Text | Type::Name,
                Type::TsVector | Type::TsQuery
            )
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
    match (value, target) {
        (Value::Null, _) => Ok(Value::Null),
        (Value::TsQuery(v), Type::TsQuery) => Ok(Value::TsQuery(v)),
        (Value::Text(v), Type::TsQuery) => Ok(Value::TsQuery(super::tsquery::input(&v)?)),
        (Value::TsQuery(v), _) => cast_context(
            Value::Text(v.output()),
            Type::Text,
            target,
            explicit,
            context,
        ),
        (Value::TsVector(v), Type::TsVector) => Ok(Value::TsVector(v)),
        (Value::Text(v), Type::TsVector) => Ok(Value::TsVector(input(&v)?)),
        (Value::TsVector(v), _) => cast_context(
            Value::Text(v.output()),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("XX000", "invalid tsvector conversion")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn normalization_roundtrip_and_position_boundaries() {
        let v = input("dog:9 cat:3B,1A,3A cat:2").unwrap();
        assert_eq!(v.output(), "'cat':1A,2,3A 'dog':9");
        let json = serde_json::to_string(&v).unwrap();
        assert_eq!(serde_json::from_str::<TsVector>(&json).unwrap(), v);
        assert!(v.valid());
        assert_eq!(input("a:1,16383C,16383A").unwrap().output(), "'a':1,16383C");
        assert_eq!(input("a:16383C,16383A").unwrap().output(), "'a':16383A");
        let text = format!(
            "a:{}",
            (1..=300)
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
        assert_eq!(input(&text).unwrap().0[0].positions.len(), 256);
    }

    #[test]
    fn stored_values_fail_closed_and_resource_bounds_are_explicit() {
        for text in [
            "cat",
            "'cat':0",
            "'cat':2,1",
            "'b' 'a'",
            "'cat':1D",
            "'cat' 'cat'",
            "'a\\0'",
        ] {
            assert!(
                serde_json::from_str::<TsVector>(&serde_json::to_string(text).unwrap()).is_err(),
                "{text}"
            );
        }
        assert_eq!(input(&"x".repeat(MAX_INPUT + 1)).unwrap_err().code, "54001");
        assert_eq!(input(&"x".repeat(2048)).unwrap_err().code, "54000");
        assert_eq!(input("a:2147483648").unwrap_err().code, "54001");
        let text = (0..=MAX_LEXEMES)
            .map(|n| format!("x{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(input(&text).unwrap_err().code, "54001");
        let mut catalog = Catalog::default();
        for sql in [
            "SELECT to_tsvector('cat')",
            "SELECT 'cat'::tsquery::tsvector",
            "SELECT NULL::tsvector::int",
        ] {
            assert!(run(sql, &mut catalog).is_err(), "{sql}");
        }
    }

    #[test]
    fn typed_defaults_and_comparison_survive_serialization() {
        let mut catalog = Catalog::default();
        run(
            "CREATE TABLE docs (v tsvector DEFAULT 'dog:2 cat:1A')",
            &mut catalog,
        )
        .unwrap();
        run("INSERT INTO docs DEFAULT VALUES", &mut catalog).unwrap();
        let mut restored: Catalog =
            serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
        restored.validate().unwrap();
        assert_eq!(
            run("SELECT v::text FROM docs", &mut restored).unwrap().rows,
            vec![vec![Value::Text("'cat':1A 'dog':2".into())]]
        );
        assert!(input("z").unwrap() < input("aa").unwrap());
        assert!(input("a:2").unwrap() < input("a:1").unwrap());
    }
}
