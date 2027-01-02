//! Text codec for the pinned regression module's three-coordinate widget.
use super::*;

// widget_out uses six significant digits and C's general format.
fn coordinate(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string().to_ascii_lowercase();
    }
    let scientific = format!("{n:.5e}");
    let (digits, exp) = scientific.split_once('e').unwrap();
    let exp = exp.parse::<i32>().unwrap();
    let trim = |s: &str| s.trim_end_matches('0').trim_end_matches('.').to_owned();
    if !(-4..6).contains(&exp) {
        format!("{}e{exp:+03}", trim(digits))
    } else if exp == 5 {
        format!("{n:.0}")
    } else {
        trim(&format!("{n:.precision$}", precision = (5 - exp) as usize))
    }
}

pub(super) fn parse(text: &str) -> Result<String> {
    let [a, b, c] = coordinates(text)?.map(|v| coordinate(v.get()));
    Ok(format!("({a},{b},{c})"))
}

pub(in crate::sql) fn coordinates(text: &str) -> Result<[crate::sql::float8::Float8; 3]> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!(r#"invalid input syntax for type widget: "{text}""#),
        )
    };
    let body = text.trim().strip_prefix('(').ok_or_else(invalid)?;
    let mut parts = body.split(')').next().unwrap().split(',');
    let mut next = || {
        parts
            .next()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .map(crate::sql::float8::Float8::new)
            .ok_or_else(invalid)
    };
    Ok([next()?, next()?, next()?])
}

// PostgreSQL record input treats an unquoted empty field as NULL.
// Quotes may enclose delimiters, and doubled quotes escape a quote.
pub(super) fn validate_row(text: &str, width: usize) -> Result<bool> {
    let Some(inner) = text
        .trim_ascii()
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
    else {
        return Ok(false);
    };
    let mut chars = inner.chars().peekable();
    for i in 0..width {
        let mut field = String::new();
        let mut quoted = false;
        let mut present = false;
        while let Some(&ch) = chars.peek() {
            if !quoted && matches!(ch, ',' | ')') {
                break;
            }
            chars.next();
            present = true;
            match ch {
                '\\' => {
                    if let Some(c) = chars.next() {
                        field.push(c)
                    } else {
                        return Ok(false);
                    }
                }
                '"' if quoted && chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = !quoted,
                c => field.push(c),
            }
        }
        if quoted {
            return Ok(false);
        }
        if present {
            parse(&field)?;
        }
        if i + 1 < width && chars.next() != Some(',') {
            return Ok(false);
        }
    }
    Ok(chars.next().is_none())
}
