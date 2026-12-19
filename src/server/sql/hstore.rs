use super::types::{Result, SqlError};
use std::cmp::Ordering;

const MAX_INPUT: usize = 1024 * 1024;
const MAX_PAIRS: usize = 16_384;
type Pairs = Vec<(String, Option<String>)>;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "Pairs", into = "Pairs")]
pub struct Hstore(Pairs);

impl PartialOrd for Hstore {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Hstore {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.0.is_empty() || other.0.is_empty() {
            return self.0.len().cmp(&other.0.len());
        }
        let order = self
            .payload()
            .cmp(other.payload())
            .then_with(|| self.0.len().cmp(&other.0.len()));
        if order != Ordering::Equal {
            return order;
        }
        self.entries().cmp(other.entries())
    }
}

fn key_order(a: &str, b: &str) -> Ordering {
    a.len()
        .cmp(&b.len())
        .then_with(|| a.as_bytes().cmp(b.as_bytes()))
}
fn limit() -> SqlError {
    SqlError::new("54000", "hstore exceeds memory budget")
}
fn check_pairs(pairs: &Pairs) -> Result<()> {
    if pairs.len() > MAX_PAIRS {
        return Err(limit());
    }
    let mut bytes = 4usize;
    for (key, value) in pairs {
        bytes = bytes
            .saturating_add(8)
            .saturating_add(key.len())
            .saturating_add(value.as_ref().map_or(0, String::len));
        if key.contains('\0') || value.as_ref().is_some_and(|s| s.contains('\0')) {
            return Err(SqlError::new(
                "22021",
                "invalid byte sequence for encoding UTF8: 0x00",
            ));
        }
    }
    if bytes > MAX_INPUT {
        return Err(limit());
    }
    Ok(())
}
impl TryFrom<Pairs> for Hstore {
    type Error = String;
    fn try_from(pairs: Pairs) -> std::result::Result<Self, String> {
        check_pairs(&pairs).map_err(|e| e.message)?;
        if pairs
            .windows(2)
            .any(|p| key_order(&p[0].0, &p[1].0) != Ordering::Less)
        {
            return Err("noncanonical stored hstore".into());
        }
        Ok(Self(pairs))
    }
}
impl From<Hstore> for Pairs {
    fn from(value: Hstore) -> Self {
        value.0
    }
}
impl Hstore {
    pub fn get(&self, key: &str) -> Option<Option<&str>> {
        self.0
            .binary_search_by(|(k, _)| key_order(k, key))
            .ok()
            .map(|i| self.0[i].1.as_deref())
    }
    pub fn delete(&self, key: &str) -> Self {
        Self(self.0.iter().filter(|(k, _)| k != key).cloned().collect())
    }
    pub fn contains(&self, other: &Self) -> bool {
        other
            .0
            .iter()
            .all(|(k, v)| self.get(k) == Some(v.as_deref()))
    }
    pub fn concat(&self, other: &Self) -> Result<Self> {
        let mut pairs = other.0.clone();
        pairs.extend(
            self.0
                .iter()
                .filter(|(k, _)| other.get(k).is_none())
                .cloned(),
        );
        Self::canonical(pairs)
    }
    pub fn pair(key: &str, value: Option<&str>) -> Result<Self> {
        Self::canonical(vec![(key.into(), value.map(str::to_owned))])
    }

    fn payload(&self) -> impl Iterator<Item = u8> + '_ {
        self.0
            .iter()
            .flat_map(|(key, value)| key.bytes().chain(value.iter().flat_map(|v| v.bytes())))
    }
    fn entries(&self) -> impl Iterator<Item = (usize, bool)> + '_ {
        self.0
            .iter()
            .scan(0, |end, (key, value)| {
                *end += key.len();
                let key_end = *end;
                *end += value.as_ref().map_or(0, String::len);
                Some([(key_end, false), (*end, value.is_none())])
            })
            .flatten()
    }
    pub fn valid(&self) -> bool {
        check_pairs(&self.0).is_ok()
            && self
                .0
                .windows(2)
                .all(|p| key_order(&p[0].0, &p[1].0) == Ordering::Less)
    }
    pub fn bytes(&self) -> usize {
        // Charge vector/string capacity and escaped output conservatively.
        128 + self
            .0
            .iter()
            .map(|(k, v)| 128 + 8 * (k.len() + v.as_ref().map_or(0, String::len)))
            .sum::<usize>()
    }
    fn canonical(mut pairs: Pairs) -> Result<Self> {
        check_pairs(&pairs)?;
        // Duplicate input keys retain the first value. PostgreSQL does not
        // promise which duplicate survives; unique stored keys are mandatory.
        pairs.sort_by(|a, b| key_order(&a.0, &b.0));
        pairs.dedup_by(|a, b| a.0 == b.0);
        Ok(Self(pairs))
    }
    pub fn output(&self) -> String {
        fn quoted(out: &mut String, text: &str) {
            out.push('"');
            for ch in text.chars() {
                if matches!(ch, '"' | '\\') {
                    out.push('\\');
                }
                out.push(ch);
            }
            out.push('"');
        }
        let mut out = String::new();
        for (i, (key, value)) in self.0.iter().enumerate() {
            if i != 0 {
                out.push_str(", ");
            }
            quoted(&mut out, key);
            out.push_str("=>");
            if let Some(value) = value {
                quoted(&mut out, value);
            } else {
                out.push_str("NULL");
            }
        }
        out
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(self.0.len() as i32).to_be_bytes());
        for (key, value) in &self.0 {
            out.extend_from_slice(&(key.len() as i32).to_be_bytes());
            out.extend_from_slice(key.as_bytes());
            if let Some(value) = value {
                out.extend_from_slice(&(value.len() as i32).to_be_bytes());
                out.extend_from_slice(value.as_bytes());
            } else {
                out.extend_from_slice(&(-1i32).to_be_bytes());
            }
        }
        out
    }
}

fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t'..=b'\r')
}
struct Parser<'a> {
    input: &'a str,
    pos: usize,
}
impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.input.as_bytes().get(self.pos).copied()
    }
    fn skip_space(&mut self) {
        while self.peek().is_some_and(space) {
            self.pos += 1;
        }
    }
    fn error(&self) -> SqlError {
        let message = if self.pos == self.input.len() {
            "syntax error in hstore: unexpected end of string".to_owned()
        } else {
            let ch = self.input[self.pos..]
                .chars()
                .next()
                .expect("remaining character");
            format!(
                "syntax error in hstore, near \"{ch}\" at position {}",
                self.pos
            )
        };
        SqlError::new("42601", message)
    }
    fn token(&mut self, value: bool) -> Result<Option<(String, bool)>> {
        self.skip_space();
        if self.peek().is_none() {
            return Ok(None);
        }
        let quoted = self.peek() == Some(b'"');
        if quoted {
            self.pos += 1;
        }
        let mut bytes = Vec::new();
        loop {
            match self.peek() {
                None if quoted || bytes.is_empty() => return Err(self.error()),
                None => break,
                Some(b'"') if quoted => {
                    self.pos += 1;
                    break;
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let b = self.peek().ok_or_else(|| self.error())?;
                    bytes.push(b);
                    self.pos += 1;
                }
                Some(b)
                    if !quoted
                        && ((b == b'=' && !value)
                            || (!bytes.is_empty() && ((b == b',' && value) || space(b)))) =>
                {
                    if bytes.is_empty() {
                        return Err(self.error());
                    }
                    break;
                }
                Some(b) => {
                    bytes.push(b);
                    self.pos += 1;
                }
            }
        }
        // Input is UTF-8; escapes only remove an ASCII backslash.
        let text = String::from_utf8(bytes).map_err(|_| SqlError::new("22021", "invalid UTF8"))?;
        Ok(Some((text, quoted)))
    }
}
pub fn input(text: &str) -> Result<Hstore> {
    if text.len() > MAX_INPUT {
        return Err(limit());
    }
    if text.contains('\0') {
        return Err(SqlError::new("22021", "invalid UTF8 NUL"));
    }
    let mut parser = Parser {
        input: text,
        pos: 0,
    };
    let mut pairs = Vec::new();
    while let Some((key, _)) = parser.token(false)? {
        if pairs.len() == MAX_PAIRS {
            return Err(limit());
        }
        parser.skip_space();
        if parser.peek() != Some(b'=') {
            return Err(parser.error());
        }
        parser.pos += 1;
        if parser.peek() != Some(b'>') {
            return Err(parser.error());
        }
        parser.pos += 1;
        let (value, quoted) = parser.token(true)?.ok_or_else(|| parser.error())?;
        let value = if !quoted && value.eq_ignore_ascii_case("null") {
            None
        } else {
            Some(value)
        };
        pairs.push((key, value));
        parser.skip_space();
        match parser.peek() {
            None => break,
            Some(b',') => parser.pos += 1,
            _ => return Err(parser.error()),
        }
    }
    Hstore::canonical(pairs)
}

pub fn decode(bytes: &[u8]) -> Result<Hstore> {
    fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Result<&'a [u8]> {
        let result = bytes
            .get(..count)
            .ok_or_else(|| SqlError::new("08P01", "insufficient data left in message"))?;
        *bytes = &bytes[count..];
        Ok(result)
    }
    fn int(bytes: &mut &[u8]) -> Result<i32> {
        Ok(i32::from_be_bytes(
            take(bytes, 4)?.try_into().expect("four bytes"),
        ))
    }
    fn text(bytes: &mut &[u8], len: usize) -> Result<String> {
        let value = take(bytes, len)?;
        if value.contains(&0) {
            return Err(SqlError::new("22021", "invalid UTF8 NUL"));
        }
        std::str::from_utf8(value)
            .map(str::to_owned)
            .map_err(|_| SqlError::new("22021", "invalid UTF8"))
    }
    if bytes.len() > MAX_INPUT {
        return Err(limit());
    }
    let mut bytes = bytes;
    let count = int(&mut bytes)?;
    if count < 0 || count as usize > MAX_PAIRS {
        return Err(limit());
    }
    let mut pairs = Vec::new();
    for _ in 0..count {
        let len = int(&mut bytes)?;
        if len < 0 {
            return Err(SqlError::new(
                "22004",
                "null value not allowed for hstore key",
            ));
        }
        let key = text(&mut bytes, len as usize)?;
        let len = int(&mut bytes)?;
        let value = if len < 0 {
            None
        } else {
            Some(text(&mut bytes, len as usize)?)
        };
        pairs.push((key, value));
    }
    if !bytes.is_empty() {
        return Err(SqlError::new("22P03", "incorrect binary data format"));
    }
    Hstore::canonical(pairs)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrips_and_nulls() {
        for text in [
            "",
            "a=>NULL",
            "a=>1,",
            "猫=>值,a=>2",
            r#"""=>"", "a\\b"=>"q\"z""#,
            "a=>1,a=>2",
        ] {
            let value = input(text).unwrap();
            assert_eq!(input(&value.output()).unwrap(), value);
            assert_eq!(decode(&value.encode()).unwrap(), value);
            let stored = serde_json::to_string(&value).unwrap();
            assert_eq!(serde_json::from_str::<Hstore>(&stored).unwrap(), value);
        }
        assert_eq!(
            input(r#"a=>"NULL",b=>nUlL"#).unwrap().output(),
            r#""a"=>"NULL", "b"=>NULL"#
        );
        assert_eq!(
            input("aa=>1,b=>2").unwrap().output(),
            r#""b"=>"2", "aa"=>"1""#
        );
    }
    #[test]
    fn limits_and_invalid_storage() {
        for stored in [
            r#"[["b",null],["a",null]]"#,
            r#"[["a",null],["a","1"]]"#,
            r#"[["a\u0000",null]]"#,
        ] {
            assert!(serde_json::from_str::<Hstore>(stored).is_err());
        }
        assert_eq!(input(&" ".repeat(MAX_INPUT + 1)).unwrap_err().code, "54000");
        let max = (0..MAX_PAIRS)
            .map(|i| format!("k{i}=>v"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(input(&max).is_ok());
        assert_eq!(input(&(max + ",extra=>v")).unwrap_err().code, "54000");
        assert_eq!(decode(&i32::MAX.to_be_bytes()).unwrap_err().code, "54000");
        for n in 0..4 {
            assert_eq!(decode(&[0; 4][..n]).unwrap_err().code, "08P01");
        }
        assert_eq!(decode(&[0, 0, 0, 0, 0]).unwrap_err().code, "22P03");
    }
    #[test]
    fn arbitrary_short_input_does_not_panic() {
        let alphabet = ['a', '=', '>', ',', ' ', '\\', '"', '猫', '\t'];
        for mut index in 0..alphabet.len().pow(4) {
            let mut text = String::new();
            for _ in 0..4 {
                text.push(alphabet[index % alphabet.len()]);
                index /= alphabet.len();
            }
            if let Ok(value) = input(&text) {
                assert_eq!(input(&value.output()).unwrap(), value);
                assert_eq!(decode(&value.encode()).unwrap(), value);
            }
        }
        for len in 0..64 {
            for byte in [0, 1, 127, 128, 255] {
                let _ = decode(&vec![byte; len]);
            }
        }
    }
    #[test]
    #[ignore = "requires freshly generated PostgreSQL hstore codec observations"]
    fn postgres_codec_contract() {
        let path = std::env::var("SQUEAL_HSTORE_REFERENCE").expect("reference JSON path");
        let cases: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(cases.as_array().unwrap().len(), 285);
        for case in cases.as_array().unwrap() {
            let result = if let Some(text) = case.get("text") {
                input(text.as_str().unwrap())
            } else {
                decode(&serde_json::from_value::<Vec<u8>>(case["binary"].clone()).unwrap())
            };
            if let Some(code) = case["error"].as_str() {
                assert_eq!(result.unwrap_err().code, code, "{case}");
            } else {
                let value = result.unwrap_or_else(|e| panic!("{case}: {e:?}"));
                assert_eq!(value.output(), case["output"].as_str().unwrap(), "{case}");
                assert_eq!(
                    value.encode(),
                    serde_json::from_value::<Vec<u8>>(case["encoded"].clone()).unwrap(),
                    "{case}"
                );
            }
        }
    }
}
