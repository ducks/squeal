//! Length-delimited text created by the configured corruption-test exports.
//! Keep invalid bytes out of String, including while concatenating and slicing.
use super::types::*;

pub(super) fn datum(bytes: Vec<u8>) -> Value {
    if bytes.contains(&0) {
        return Value::RawText(bytes);
    }
    match String::from_utf8(bytes) {
        Ok(s) => Value::Text(s),
        Err(e) => Value::RawText(e.into_bytes()),
    }
}

pub(super) fn bytes(value: &Value) -> Result<&[u8]> {
    match value {
        Value::Text(s) => Ok(s.as_bytes()),
        Value::RawText(b) => Ok(b),
        _ => Err(SqlError::new("XX000", "invalid text datum")),
    }
}

pub(super) fn width(lead: u8) -> usize {
    match lead {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    }
}

fn checked(b: &[u8]) -> Result<usize> {
    let len = width(b[0]);
    if len > b.len() {
        return Err(super::encoding::invalid("UTF8", b));
    }
    Ok(len)
}

pub(super) fn mblen(func: &str, encoding: &str, value: &Value, offset: i64) -> Result<Value> {
    let b = bytes(value)?
        .get(offset as usize..)
        .ok_or_else(|| SqlError::new("22023", "invalid byte offset"))?;
    let lead = b.first().copied().unwrap_or(0);
    let n = match func {
        "pg_mblen_unbounded" => width(lead),
        "pg_encoding_mblen" if super::encoding::utf8(encoding) => width(lead),
        "pg_encoding_mblen" if encoding.eq_ignore_ascii_case("GB18030") => {
            if lead < 128 {
                1
            } else if b.get(1).is_some_and(u8::is_ascii_digit) {
                4
            } else {
                2
            }
        }
        "pg_mblen_cstr" => {
            let c = b.split(|&x| x == 0).next().unwrap();
            if c.is_empty() { 1 } else { checked(c)? }
        }
        "pg_mblen_with_len" | "pg_mblen_range" if !b.is_empty() => checked(b)?,
        _ => {
            return Err(SqlError::new(
                "0A000",
                "unsupported multibyte length request",
            ));
        }
    };
    Ok(Value::Integer(n as i64))
}

// Length and substring stop at a boundary NUL. Never inspect bytes past
// the requested end, which may be followed by a truncated character.
fn advance(b: &[u8], n: usize) -> Result<(usize, usize)> {
    let mut i = 0;
    let mut count = 0;
    while count < n && i < b.len() && b[i] != 0 {
        i += checked(&b[i..])?;
        count += 1;
    }
    Ok((i, count))
}

pub(super) fn length(b: &[u8]) -> Result<usize> {
    Ok(advance(b, usize::MAX)?.1)
}

pub(super) fn slice(b: &[u8], skip: usize, count: usize) -> Result<Value> {
    let start = advance(b, skip)?.0;
    let len = advance(&b[start..], count)?.0;
    Ok(datum(b[start..start + len].to_vec()))
}

pub(super) fn reverse(b: &[u8]) -> Result<Value> {
    let mut out = vec![0; b.len()];
    let mut i = 0;
    while i < b.len() {
        let n = checked(&b[i..])?;
        out[b.len() - i - n..b.len() - i].copy_from_slice(&b[i..i + n]);
        i += n;
    }
    Ok(datum(out))
}

pub(super) fn ascii(b: &[u8]) -> Result<Value> {
    let len = width(b[0]);
    let c = b
        .get(..len)
        .and_then(|s| std::str::from_utf8(s).ok())
        .and_then(|s| s.chars().next())
        .ok_or_else(|| SqlError::new("22021", "invalid byte sequence for encoding \"UTF8\""))?;
    Ok(Value::Integer(c as i64))
}

// The wide-character conversion masks the tail bytes without validating them.
pub(super) fn decode(unit: &[u8]) -> u32 {
    if unit.len() == 1 {
        return u32::from(unit[0]);
    }
    let lead = unit[0] & (0x7f >> unit.len());
    unit[1..]
        .iter()
        .fold(u32::from(lead), |c, b| (c << 6) | u32::from(b & 63))
}
