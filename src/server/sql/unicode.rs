use super::{
    functions::Function,
    types::{Result, SqlError, Value},
};
use unicode_normalization::UnicodeNormalization;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

const MAX_BYTES: usize = 1024 * 1024;

fn too_large() -> SqlError {
    SqlError::new("54000", "normalization size limit exceeded")
}

fn normalize(function: Function, text: &str, chars: impl Iterator<Item = char>) -> Result<Value> {
    if function == Function::IsNormalized {
        return Ok(Value::Bool(text.chars().eq(chars)));
    }
    let mut result = String::with_capacity(text.len());
    for c in chars {
        if result.len() + c.len_utf8() > MAX_BYTES {
            return Err(too_large());
        }
        result.push(c);
    }
    Ok(Value::Text(result))
}

pub(super) fn evaluate(function: Function, args: &[Value]) -> Result<Value> {
    if args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    match (function, args) {
        (Function::UnicodeVersion, []) => {
            let (major, minor, _) = unicode_normalization::UNICODE_VERSION;
            Ok(Value::Text(format!("{major}.{minor}")))
        }
        (Function::UnicodeAssigned, [Value::Text(text)]) => {
            Ok(Value::Bool(text.chars().all(|c| {
                c.general_category() != GeneralCategory::Unassigned
            })))
        }
        (Function::Normalize | Function::IsNormalized, [Value::Text(text), Value::Text(form)]) => {
            if text.len() > MAX_BYTES {
                return Err(too_large());
            }
            match form.to_ascii_uppercase().as_str() {
                "NFC" => normalize(function, text, text.nfc()),
                "NFD" => normalize(function, text, text.nfd()),
                "NFKC" => normalize(function, text, text.nfkc()),
                "NFKD" => normalize(function, text, text.nfkd()),
                _ => Err(SqlError::new(
                    "22023",
                    format!("invalid normalization form: {form}"),
                )),
            }
        }
        _ => Err(SqlError::new("XX000", "invalid Unicode arguments")),
    }
}

// Decode U& strings and identifiers. UTF-16 surrogate pairs may occur as
// two escapes while a single six-digit escape carries a full code point.
pub(super) fn unescape(raw: &str, position: usize, escape: char) -> Result<String> {
    let mut result = String::with_capacity(raw.len());
    let mut chars = raw.chars().enumerate().peekable();
    let mut high: Option<u32> = None;
    while let Some((offset, c)) = chars.next() {
        let at = position + 3 + offset;
        let invalid_pair = || SqlError::new("42601", "invalid Unicode surrogate pair").at(at);
        let scalar = if c != escape {
            c as u32
        } else if chars.next_if(|(_, c)| *c == escape).is_some() {
            escape as u32
        } else {
            let width = if chars.next_if(|(_, c)| *c == '+').is_some() {
                6
            } else {
                4
            };
            let mut n = 0;
            for _ in 0..width {
                let digit = chars
                    .next()
                    .and_then(|(_, c)| c.to_digit(16))
                    .ok_or_else(|| {
                        SqlError::new("42601", "invalid Unicode escape")
                            .hint(r"Unicode escapes must be \XXXX or \+XXXXXX.")
                            .at(at)
                    })?;
                n = n * 16 + digit;
            }
            n
        };
        let scalar = if let Some(first) = high.take() {
            if !(0xdc00..=0xdfff).contains(&scalar) {
                return Err(invalid_pair());
            }
            0x10000u32 + ((first - 0xd800) << 10) + scalar - 0xdc00
        } else if (0xd800..=0xdbff).contains(&scalar) {
            high = Some(scalar);
            continue;
        } else if (0xdc00..=0xdfff).contains(&scalar) {
            return Err(invalid_pair());
        } else {
            scalar
        };
        result.push(
            char::from_u32(scalar)
                .filter(|c| *c != '\0')
                .ok_or_else(|| SqlError::new("42601", "invalid Unicode escape value").at(at))?,
        );
    }
    if high.is_some() {
        return Err(SqlError::new("42601", "invalid Unicode surrogate pair")
            .at(position + 3 + raw.chars().count()));
    }
    Ok(result)
}

#[test]
fn postgres_unicode_data() {
    assert_eq!(unicode_normalization::UNICODE_VERSION, (16, 0, 0));
    assert_eq!(unicode_properties::UNICODE_VERSION, (16, 0, 0));
}

#[test]
fn bounded_normalization() {
    for text in ["a".repeat(MAX_BYTES + 1), "ﷺ".repeat(MAX_BYTES / 16)] {
        let args = [Value::Text(text), Value::Text("NFKD".into())];
        assert_eq!(
            evaluate(Function::Normalize, &args).unwrap_err().code,
            "54000"
        );
    }
}

#[test]
fn normalization_nesting_limit() {
    let sql = format!("SELECT {}'x'{}", "normalize(".repeat(65), ")".repeat(65));
    assert_eq!(super::parser::parse(&sql).unwrap_err().code, "54000");
}
