use super::types::*;
use std::cmp::Ordering;

const MAX_BYTES: usize = 64 * 1024;
const MAX_TERMS: usize = 256;
const MAX_DISTANCE: u16 = 16384;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TsQuery(pub Vec<Term>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub word: String,
    pub prefix: bool,
    pub weights: u8,
    // Distance from the previous operand. The first term and AND use None.
    pub distance: Option<u16>,
}

impl TryFrom<String> for TsQuery {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        let parsed = input(&value).map_err(|e| e.message)?;
        if parsed.output() != value {
            return Err("noncanonical stored tsquery".into());
        }
        Ok(parsed)
    }
}

impl From<TsQuery> for String {
    fn from(value: TsQuery) -> String {
        value.output()
    }
}

fn capacity() -> SqlError {
    SqlError::new("54001", "tsquery value limit exceeded")
}

fn unsupported() -> SqlError {
    SqlError::new(
        "0A000",
        "only flat tsquery conjunctions or phrase chains are supported",
    )
}

fn distance_error() -> SqlError {
    SqlError::new(
        "22023",
        format!(
            "distance in phrase operator must be an integer value between zero and {MAX_DISTANCE} inclusive"
        ),
    )
}

pub fn input(original: &str) -> Result<TsQuery> {
    if original.len() > MAX_BYTES {
        return Err(capacity());
    }
    let syntax = || SqlError::new("42601", format!("syntax error in tsquery: \"{original}\""));
    if original.contains('\0') {
        return Err(syntax());
    }
    let mut terms = Vec::new();
    let mut chars = original.chars().peekable();
    let mut distance = None;
    loop {
        while chars.next_if(|c| c.is_ascii_whitespace()).is_some() {}
        match chars.peek() {
            None if terms.is_empty() => break,
            None => {
                return Err(SqlError::new(
                    "42601",
                    format!("no operand in tsquery: \"{original}\""),
                ));
            }
            Some('!' | '(') => return Err(unsupported()),
            _ => {}
        }
        if terms.len() >= MAX_TERMS {
            return Err(capacity());
        }
        let quoted = chars.next_if_eq(&'\'').is_some();
        let mut word = String::new();
        loop {
            let Some(&c) = chars.peek() else {
                if quoted {
                    return Err(syntax());
                }
                break;
            };
            if !quoted
                && (c.is_ascii_whitespace() || matches!(c, '!' | '&' | '|' | '(' | ')' | '<' | ':'))
            {
                break;
            }
            chars.next();
            if c == '\\' {
                word.push(chars.next().ok_or_else(syntax)?);
            } else if quoted && c == '\'' && chars.next_if_eq(&'\'').is_none() {
                break;
            } else {
                word.push(c);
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
        let mut term = Term {
            word,
            prefix: false,
            weights: 0,
            distance,
        };
        if chars.next_if_eq(&':').is_some() {
            while let Some(c) = chars.next_if(|c| matches!(c, '*' | 'a'..='d' | 'A'..='D')) {
                if c == '*' {
                    term.prefix = true;
                } else {
                    term.weights |= 8 >> (c.to_ascii_uppercase() as u8 - b'A');
                }
            }
        }
        terms.push(term);
        while chars.next_if(|c| c.is_ascii_whitespace()).is_some() {}
        distance = match chars.next() {
            None => break,
            Some('&') => None,
            Some('<') => {
                let gap = if chars.next_if_eq(&'-').is_some() {
                    1
                } else {
                    if !chars.peek().is_some_and(char::is_ascii_digit) {
                        return Err(syntax());
                    }
                    let mut gap = 0u32;
                    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                        gap = gap * 10 + u32::from(digit as u8 - b'0');
                        if gap > u32::from(MAX_DISTANCE) {
                            return Err(distance_error());
                        }
                    }
                    gap as u16
                };
                chars.next_if_eq(&'>').ok_or_else(syntax)?;
                Some(gap)
            }
            Some('|' | '(' | ')') => return Err(unsupported()),
            _ => return Err(syntax()),
        };
    }
    checked(terms)
}

pub(super) fn checked(terms: Vec<Term>) -> Result<TsQuery> {
    if terms.len() > MAX_TERMS {
        return Err(capacity());
    }
    let phrase = terms.get(1).is_some_and(|term| term.distance.is_some());
    for (i, term) in terms.iter().enumerate() {
        if term.distance.is_some() != (i != 0 && phrase) {
            return Err(unsupported());
        }
        if term.distance.is_some_and(|d| d > MAX_DISTANCE) {
            return Err(distance_error());
        }
        if term.word.len() > 2047 {
            return Err(capacity());
        }
        if term.word.is_empty() || term.word.contains('\0') || term.weights > 15 {
            return Err(SqlError::new("XX000", "invalid tsquery operand"));
        }
    }
    let query = TsQuery(terms);
    if query.output().len() > MAX_BYTES {
        return Err(capacity());
    }
    Ok(query)
}

impl TsQuery {
    pub fn output(&self) -> String {
        let mut out = String::new();
        for term in &self.0 {
            if !out.is_empty() {
                match term.distance {
                    None => out.push_str(" & "),
                    Some(1) => out.push_str(" <-> "),
                    Some(n) => out.push_str(&format!(" <{n}> ")),
                }
            }
            out.push('\'');
            out.push_str(&term.word.replace('\\', "\\\\").replace('\'', "''"));
            out.push('\'');
            if term.prefix || term.weights != 0 {
                out.push(':');
                if term.prefix {
                    out.push('*');
                }
                for (i, letter) in "ABCD".chars().enumerate() {
                    if term.weights & (8 >> i) != 0 {
                        out.push(letter);
                    }
                }
            }
        }
        out
    }

    pub fn valid(&self) -> bool {
        input(&self.output()).is_ok_and(|value| value.0 == self.0)
    }

    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + self
                .0
                .iter()
                .map(|t| size_of::<Term>() + t.word.len())
                .sum::<usize>()
    }

    // The wire tree stores each operator followed by its right and left children.
    pub fn binary(&self) -> Vec<u8> {
        let count = (self.0.len() as u32 * 2).saturating_sub(1);
        let mut out = count.to_be_bytes().to_vec();
        for (i, term) in self.0.iter().enumerate().rev() {
            if let Some(n) = term.distance {
                out.extend([2, 4]);
                out.extend(n.to_be_bytes());
            } else if i != 0 {
                out.extend([2, 2]);
            }
            out.extend([1, term.weights, term.prefix as u8]);
            out.extend(term.word.as_bytes());
            out.push(0);
        }
        out
    }
}

pub fn from_binary(bytes: &[u8]) -> Result<TsQuery> {
    let invalid = || SqlError::new("22P03", "invalid binary tsquery");
    let (count, mut data) = bytes.split_first_chunk::<4>().ok_or_else(invalid)?;
    let count = u32::from_be_bytes(*count) as usize;
    if count > MAX_TERMS * 2 - 1 || bytes.len() > MAX_BYTES + MAX_TERMS * 6 {
        return Err(capacity());
    }
    if count != 0 && count % 2 == 0 {
        return Err(invalid());
    }
    let mut terms = Vec::new();
    for i in (0..count.div_ceil(2)).rev() {
        let distance = if i == 0 {
            None
        } else if let Some(rest) = data.strip_prefix(&[2, 4]) {
            let (n, rest) = rest.split_first_chunk::<2>().ok_or_else(invalid)?;
            let n = u16::from_be_bytes(*n);
            if n > MAX_DISTANCE {
                return Err(SqlError::new(
                    "XX000",
                    format!("invalid tsquery: invalid phrase distance {n}"),
                ));
            }
            data = rest;
            Some(n)
        } else {
            data = data.strip_prefix(&[2, 2]).ok_or_else(unsupported)?;
            None
        };
        let (&[1, weights, prefix], rest) = data.split_first_chunk::<3>().ok_or_else(invalid)?
        else {
            return Err(unsupported());
        };
        let end = rest.iter().position(|b| *b == 0).ok_or_else(invalid)?;
        if weights > 15 || !(1..=2047).contains(&end) {
            return Err(SqlError::new("XX000", "invalid tsquery operand"));
        }
        let word = std::str::from_utf8(&rest[..end])
            .map_err(|_| SqlError::new("22021", "invalid tsquery encoding"))?;
        terms.push(Term {
            word: word.into(),
            weights,
            prefix: prefix != 0,
            distance,
        });
        data = &rest[end + 1..];
    }
    if !data.is_empty() {
        return Err(invalid());
    }
    terms.reverse();
    checked(terms)
}

// PostgreSQL's legacy operand sort key uses reflected CRC table entries
// with a left shift and compares the resulting value as a signed integer.
fn sort_key(word: &str) -> i32 {
    let mut crc = u32::MAX;
    for byte in word.bytes() {
        let mut entry = (crc >> 24) ^ u32::from(byte);
        for _ in 0..8 {
            entry = (entry >> 1) ^ if entry & 1 != 0 { 0xedb88320 } else { 0 };
        }
        crc = (crc << 8) ^ entry;
    }
    !crc as i32
}

impl Ord for TsQuery {
    fn cmp(&self, other: &Self) -> Ordering {
        let size = |q: &Self| q.0.iter().map(|t| t.word.len()).sum::<usize>();
        let key = |t: &Term| std::cmp::Reverse(sort_key(&t.word));
        self.0
            .len()
            .cmp(&other.0.len())
            .then_with(|| size(self).cmp(&size(other)))
            .then_with(|| {
                for (a, b) in self.0.iter().rev().zip(other.0.iter().rev()) {
                    let order = b
                        .distance
                        .is_some()
                        .cmp(&a.distance.is_some())
                        .then_with(|| key(a).cmp(&key(b)))
                        .then_with(|| a.word.cmp(&b.word));
                    if order != Ordering::Equal {
                        return order;
                    }
                }
                // Distances compare when unwinding the left-associated tree.
                other
                    .0
                    .iter()
                    .map(|t| t.distance)
                    .cmp(self.0.iter().map(|t| t.distance))
            })
    }
}

impl PartialOrd for TsQuery {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for TsQuery {
    fn eq(&self, other: &Self) -> bool {
        // SQL comparison ignores prefix and weight modifiers.
        self.0
            .iter()
            .map(|t| (&t.word, t.distance))
            .eq(other.0.iter().map(|t| (&t.word, t.distance)))
    }
}
impl Eq for TsQuery {}
