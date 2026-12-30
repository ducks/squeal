//! Match wide characters but copy captures from the original text datum.
use super::replacement::scan;
use crate::sql::{raw_text, types::*};

pub(in crate::sql) fn replace_raw(bytes: &[u8], pattern: &str, to: &str) -> Result<Value> {
    if bytes.len() > 256 * 1024 {
        return Err(SqlError::new(
            "54000",
            "regular expression work limit exceeded",
        ));
    }
    let mut chars = String::new();
    let mut offsets = Vec::new();
    let mut i = 0;
    while i < bytes.len() && bytes[i] != 0 {
        let n = raw_text::width(bytes[i]);
        if i + n > bytes.len() {
            break;
        }
        let c = raw_text::decode(&bytes[i..i + n]);
        chars.push(char::from_u32(c).unwrap_or(char::REPLACEMENT_CHARACTER));
        offsets.resize(chars.len(), i);
        i += n;
    }
    offsets.push(i);
    let mut matches = scan::<18>(&chars, pattern, Default::default(), 0)?;
    let Some((start, hit)) = matches.hits.next() else {
        return Ok(raw_text::datum(bytes[..i].to_vec()));
    };
    let end = hit.end as usize - 1;
    let mut out = bytes[..offsets[start]].to_vec();
    let mut iter = to.bytes().peekable();
    while let Some(ch) = iter.next() {
        if ch == b'\\' {
            match iter.peek().copied() {
                Some(d @ b'1'..=b'9') => {
                    iter.next();
                    if let Some(r) = hit.capture((d - b'1') as usize) {
                        out.extend_from_slice(&bytes[offsets[r.start]..offsets[r.end]]);
                    }
                }
                Some(b'&') => {
                    iter.next();
                    out.extend_from_slice(&bytes[offsets[start]..offsets[end]]);
                }
                Some(b'\\') => {
                    iter.next();
                    out.push(ch);
                }
                _ => out.push(ch),
            }
        } else {
            out.push(ch);
        }
        if out.len() > super::MAX_BYTES {
            return Err(SqlError::new("54000", "replacement result too large"));
        }
    }
    out.extend_from_slice(&bytes[offsets[end]..i]);
    Ok(raw_text::datum(out))
}
