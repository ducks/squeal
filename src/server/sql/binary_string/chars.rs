//! Character counts are Unicode scalar counts. Storage limits are in bytes.
use super::*;
use std::collections::HashMap;

const MAX_BYTES: usize = 1024 * 1024;
const MAX_MAPPINGS: usize = 65_536;

fn limit() -> SqlError {
    SqlError::new("54000", "text result exceeds size limit")
}

pub(super) fn pad(text: &str, width: i64, fill: &str, left: bool) -> Result<String> {
    let width = width.max(0) as usize;
    let end = text
        .char_indices()
        .nth(width)
        .map_or(text.len(), |(i, _)| i);
    if end > MAX_BYTES {
        return Err(limit());
    }
    let text = &text[..end];
    let count = if fill.is_empty() {
        0
    } else {
        width - text.chars().count()
    };
    if count > MAX_BYTES - end {
        return Err(limit());
    }
    let mut output = String::with_capacity(end + count);
    if !left {
        output.push_str(text);
    }
    let mut bytes = end;
    for c in fill.chars().cycle().take(count) {
        bytes += c.len_utf8();
        if bytes > MAX_BYTES {
            return Err(limit());
        }
        output.push(c);
    }
    if left {
        output.push_str(text);
    }
    Ok(output)
}

pub(super) fn translate(text: &str, from: &str, to: &str) -> Result<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let mut mapping = HashMap::new();
    let mut replacements = to.chars();
    for c in from.chars() {
        // Duplicate keys consume a position but the first mapping wins.
        mapping.entry(c).or_insert(replacements.next());
        if mapping.len() > MAX_MAPPINGS {
            return Err(SqlError::new("54000", "too many translation characters"));
        }
    }
    let mut output = String::with_capacity(text.len().min(MAX_BYTES));
    for c in text.chars() {
        if let Some(mapped) = mapping.get(&c).copied().unwrap_or(Some(c)) {
            if output.len() + mapped.len_utf8() > MAX_BYTES {
                return Err(limit());
            }
            output.push(mapped);
        }
    }
    Ok(output)
}
