use super::{discovery::Kind, jsonb::write_string, types::*};

pub(crate) const TYPE: Type = Type::Scalar(Kind::JsonPath);

fn syntax(message: &str, token: &str) -> SqlError {
    let location = if token.is_empty() {
        "at end".into()
    } else {
        format!("at or near \"{token}\"")
    };
    SqlError::new("42601", format!("{message} {location} of jsonpath input"))
}

fn surrogate(high: bool) -> SqlError {
    SqlError::new("22P02", "invalid input syntax for type jsonpath").detail(if high {
        "Unicode high surrogate must not follow a high surrogate."
    } else {
        "Unicode low surrogate must follow a high surrogate."
    })
}

fn scalar(value: u32) -> Result<char> {
    if value == 0 {
        return Err(
            SqlError::new("22P05", "unsupported Unicode escape sequence")
                .detail(r"\u0000 cannot be converted to text."),
        );
    }
    char::from_u32(value).ok_or_else(|| SqlError::new("42601", "invalid Unicode code point"))
}

fn eat(text: &mut &str, prefix: &str) -> bool {
    if let Some(rest) = text.strip_prefix(prefix) {
        *text = rest;
        true
    } else {
        false
    }
}

fn hex(text: &mut &str, start: &str, unicode: bool) -> Result<u32> {
    let braces = unicode && eat(text, "{");
    let width = if braces {
        6
    } else if unicode {
        4
    } else {
        2
    };
    let n = text
        .bytes()
        .take(width)
        .take_while(u8::is_ascii_hexdigit)
        .count();
    let digits = &text[..n];
    *text = &text[n..];
    if !(if braces {
        n > 0 && eat(text, "}")
    } else {
        n == width
    }) {
        let message = if unicode {
            "invalid Unicode escape sequence"
        } else {
            "invalid hexadecimal character sequence"
        };
        return Err(syntax(message, &start[..start.len() - text.len()]));
    }
    Ok(u32::from_str_radix(digits, 16).expect("bounded hexadecimal digits"))
}

fn unicode(text: &mut &str, out: &mut String) -> Result<()> {
    // A run of adjacent Unicode escapes is a single token. A malformed
    // suffix takes precedence over surrogate validation of that token.
    let start = *text;
    let mut units = Vec::new();
    while eat(text, r"\u") {
        units.push(hex(text, start, true)?);
    }
    let mut high = None;
    for value in units {
        match value {
            0xd800..=0xdbff => {
                if high.replace(value).is_some() {
                    return Err(surrogate(true));
                }
            }
            0xdc00..=0xdfff => {
                let first = high.take().ok_or_else(|| surrogate(false))?;
                out.push(scalar(
                    0x10000 + ((first - 0xd800) << 10) + (value - 0xdc00),
                )?);
            }
            _ if high.is_some() => return Err(surrogate(false)),
            _ => out.push(scalar(value)?),
        }
    }
    if high.is_some() {
        return Err(surrogate(false));
    }
    Ok(())
}

fn space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n' | '\x0c')
}

fn special(c: char) -> bool {
    space(c) || "?%$.[]{}()|&!=<>@#,*:-+/\"".contains(c)
}

fn string(text: &mut &str, out: &mut String) -> Result<()> {
    let quoted = eat(text, "\"");
    let mut value = String::new();
    while let Some(c) = text.chars().next() {
        if quoted && eat(text, "\"") {
            write_string(&value, out);
            return Ok(());
        }
        if !quoted && special(c) {
            break;
        }
        if text.starts_with(r"\u") {
            unicode(text, &mut value)?;
        } else if text.starts_with(r"\x") {
            let start = *text;
            *text = &text[2..];
            value.push(scalar(hex(text, start, false)?)?);
        } else if eat(text, "\\") {
            let escaped = text
                .chars()
                .next()
                .ok_or_else(|| syntax("unexpected end after backslash", "\\"))?;
            *text = &text[escaped.len_utf8()..];
            value.push(match escaped {
                'b' => '\x08',
                'f' => '\x0c',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'v' => '\x0b',
                other => other,
            });
        } else {
            *text = &text[c.len_utf8()..];
            value.push(c);
        }
    }
    if quoted {
        return Err(syntax("unterminated quoted string", ""));
    }
    if value.is_empty() {
        return Err(syntax("syntax error", text.get(..1).unwrap_or("")));
    }
    write_string(&value, out);
    Ok(())
}

fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported jsonpath expression")
}

pub(super) fn parse(original: &str) -> Result<String> {
    let mut text = original.trim_matches(space);
    if text.is_empty() {
        return Err(SqlError::new(
            "22P02",
            format!("invalid input syntax for type jsonpath: \"{original}\""),
        ));
    }
    let mut out = String::new();
    if let Some((mode, tail)) = text.split_once(space) {
        if mode.eq_ignore_ascii_case("strict") || mode.eq_ignore_ascii_case("lax") {
            if mode.eq_ignore_ascii_case("strict") {
                out.push_str("strict ");
            }
            text = tail.trim_start_matches(space);
        }
    }
    if eat(&mut text, "$") {
        out.push('$');
        if text.starts_with('"') || text.starts_with(|c| !special(c)) {
            string(&mut text, &mut out)?;
        }
    } else if text.starts_with('"') {
        string(&mut text, &mut out)?;
    } else if matches!(text, "null" | "true" | "false") {
        out.push_str(text);
        return Ok(out);
    } else if text.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.')) {
        let digits = text.trim_start_matches(['+', '-']);
        if digits.starts_with('0') && digits.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
            return Err(syntax("trailing junk after numeric literal", &digits[..2]));
        }
        let numeric = super::numeric::input(text)
            .map_err(|e| if e.code == "22P02" { unsupported() } else { e })?;
        out.push_str(&numeric.output());
        return Ok(out);
    } else if !text.contains(special) {
        return Err(syntax("syntax error", ""));
    } else {
        return Err(unsupported());
    }
    while !text.is_empty() {
        text = text.trim_start_matches(space);
        if !eat(&mut text, ".") {
            return Err(unsupported());
        }
        text = text.trim_start_matches(space);
        out.push('.');
        if eat(&mut text, "*") {
            out.push('*');
        } else if text.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            let length = text.bytes().take_while(u8::is_ascii_digit).count();
            return Err(syntax("syntax error", &format!(".{}", &text[..length])));
        } else {
            string(&mut text, &mut out)?;
        }
    }
    Ok(out)
}
