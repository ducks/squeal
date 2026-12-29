use super::{Result, SqlError, Token, TokenKind};

// Only a bare single quote after a newline resumes the previous scanner
// mode. Leave trivia untouched when lookahead fails, including block comments.
pub(super) fn continuation(chars: &[char], i: &mut usize) -> bool {
    let mut cursor = *i;
    let mut newline = false;
    loop {
        match &chars[cursor..] {
            ['\n' | '\r', ..] => newline = true,
            [' ' | '\t' | '\x0b' | '\x0c', ..] => {}
            ['-', '-', ..] => {
                while cursor < chars.len() && !matches!(chars[cursor], '\r' | '\n') {
                    cursor += 1;
                }
                continue;
            }
            ['\'', ..] if newline => {
                *i = cursor + 1;
                return true;
            }
            _ => return false,
        }
        cursor += 1;
    }
}

pub(super) fn unicode_prefix(chars: &[char]) -> bool {
    matches!(chars, ['u' | 'U', '&', '\'' | '"', ..])
}

// The optional UESCAPE clause is token lookahead. It can contain comments
// or an escape string, so let the scanner read it before decoding U& tokens.
pub(super) fn decode_tokens(chars: &[char], tokens: Vec<Token>) -> Result<Vec<Token>> {
    let mut decoded = Vec::with_capacity(tokens.len());
    let mut tokens = tokens.into_iter().peekable();
    while let Some(mut token) = tokens.next() {
        if unicode_prefix(&chars[token.position - 1..]) {
            let mut escape = '\\';
            if matches!(tokens.peek().map(|t| &t.kind), Some(TokenKind::Word(w)) if w == "uescape")
            {
                tokens.next();
                let message = "UESCAPE must be followed by a simple string literal";
                let Some(arg) = tokens.next() else {
                    return Err(syntax(message, &[], chars.len()));
                };
                let start = arg.position - 1;
                let fail = |reason| syntax(reason, &chars[start..arg.end], start);
                let TokenKind::String(value) = arg.kind else {
                    return Err(fail(message));
                };
                if unicode_prefix(&chars[start..]) {
                    return Err(fail(message));
                }
                if value.len() != 1
                    || value.as_bytes()[0].is_ascii_hexdigit()
                    || matches!(
                        value.as_bytes()[0],
                        b'+' | b'\'' | b'"' | b' ' | b'\t'..=b'\r'
                    )
                {
                    return Err(fail("invalid Unicode escape character"));
                }
                escape = value.as_bytes()[0] as char;
                token.end = arg.end;
            }
            match &mut token.kind {
                TokenKind::String(value) | TokenKind::Quoted(value) => {
                    *value = super::super::unicode::unescape(value, token.position, escape)?;
                }
                _ => unreachable!("U& quote prefix always starts a string or identifier"),
            }
        }
        decoded.push(token);
    }
    Ok(decoded)
}

pub(super) fn syntax(message: &str, token: &[char], index: usize) -> SqlError {
    let context = if token.is_empty() {
        "at end of input".into()
    } else {
        format!("at or near \"{}\"", token.iter().collect::<String>())
    };
    SqlError::new("42601", format!("{message} {context}")).at(index + 1)
}

fn unicode(chars: &[char], i: &mut usize) -> Result<char> {
    let mut high = None;
    loop {
        let start = *i;
        let width = match &chars[start..] {
            ['\\', 'u', ..] => 4,
            ['\\', 'U', ..] => 8,
            tail => {
                return Err(syntax(
                    "invalid Unicode surrogate pair",
                    &tail[..tail.len().min(1)],
                    start,
                ));
            }
        };
        *i += 2;
        let mut value = 0;
        for _ in 0..width {
            let digit = chars.get(*i).and_then(|c| c.to_digit(16)).ok_or_else(|| {
                SqlError::new("22025", "invalid Unicode escape")
                    .hint(r"Unicode escapes must be \uXXXX or \UXXXXXXXX.")
                    .at(start + 1)
            })?;
            value = value * 16 + digit;
            *i += 1;
        }
        let token = &chars[start..*i];
        match (high, value) {
            (None, 0xd800..=0xdbff) => {
                high = Some(value);
                continue;
            }
            (Some(first), 0xdc00..=0xdfff) => {
                value = 0x10000 + ((first - 0xd800) << 10) + (value - 0xdc00);
            }
            (Some(_), _) | (None, 0xdc00..=0xdfff) => {
                return Err(syntax("invalid Unicode surrogate pair", token, start));
            }
            _ => {}
        }
        return char::from_u32(value)
            .filter(|c| *c != '\0')
            .ok_or_else(|| syntax("invalid Unicode escape value", token, start));
    }
}

// Like pg_utf_mblen, report the entire attempted character, including
// any invalid continuation bytes, up to the end of the literal.
fn invalid_bytes(bytes: &[u8]) -> SqlError {
    let width = match bytes[0] {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    };
    let text = bytes
        .iter()
        .take(width)
        .map(|byte| format!("0x{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    SqlError::new(
        "22021",
        format!("invalid byte sequence for encoding \"UTF8\": {text}"),
    )
}

fn byte_escape(chars: &[char], i: &mut usize, radix: u32, width: usize) -> u8 {
    let mut value = 0;
    for _ in 0..width {
        let Some(digit) = chars.get(*i).and_then(|c| c.to_digit(radix)) else {
            break;
        };
        value = value * radix + digit;
        *i += 1;
    }
    value as u8
}

pub(super) fn parse(chars: &[char], i: &mut usize) -> Result<String> {
    decode(chars, i, *i - 2, None)
}

fn warning(escaped: char, start: usize) -> SqlError {
    let (message, hint) = match escaped {
        '\'' => (
            r"nonstandard use of \' in a string literal",
            "Use '' to write quotes in strings, or use the escape string syntax (E'...').",
        ),
        '\\' => (
            r"nonstandard use of \\ in a string literal",
            r"Use the escape string syntax for backslashes, e.g., E'\\'.",
        ),
        _ => (
            "nonstandard use of escape in a string literal",
            r"Use the escape string syntax for escapes, e.g., E'\r\n'.",
        ),
    };
    SqlError::new("22P06", message).hint(hint).at(start + 1)
}

pub(super) fn decode(
    chars: &[char],
    i: &mut usize,
    start: usize,
    mut warnings: Option<&mut Vec<SqlError>>,
) -> Result<String> {
    let unterminated = || syntax("unterminated quoted string", &chars[start..], start);
    let mut bytes = Vec::new();
    loop {
        if let ['\\', escaped, ..] = &chars[*i..] {
            if let Some(warnings) = warnings.take() {
                // Malformed Unicode escape syntax takes precedence over a
                // warning. A complete escape still warns for invalid scalars.
                let digits = match escaped {
                    'u' => 4,
                    'U' => 8,
                    _ => 0,
                };
                if chars
                    .get(*i + 2..*i + 2 + digits)
                    .is_some_and(|s| s.iter().all(char::is_ascii_hexdigit))
                {
                    warnings.push(warning(*escaped, start));
                }
            }
        }
        let c = match &chars[*i..] {
            [] | ['\\'] => return Err(unterminated()),
            ['\'', '\'', ..] => {
                *i += 2;
                '\''
            }
            ['\'', ..] => {
                *i += 1;
                if continuation(chars, i) {
                    continue;
                }
                break;
            }
            ['\\', 'u' | 'U', ..] => unicode(chars, i)?,
            ['\\', 'x', digit, ..] if digit.is_ascii_hexdigit() => {
                *i += 2;
                bytes.push(byte_escape(chars, i, 16, 2));
                continue;
            }
            ['\\', '0'..='7', ..] => {
                *i += 1;
                bytes.push(byte_escape(chars, i, 8, 3));
                continue;
            }
            ['\\', escape, ..] => {
                *i += 2;
                match escape {
                    'b' => '\x08',
                    'f' => '\x0c',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    other => *other,
                }
            }
            [other, ..] => {
                *i += 1;
                *other
            }
        };
        bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    }
    // Octal and hexadecimal escapes can supply separate bytes of one character.
    let result = String::from_utf8(bytes).map_err(|err| {
        let offset = err.utf8_error().valid_up_to();
        if err.as_bytes()[..offset].contains(&0) {
            invalid_bytes(&[0])
        } else {
            invalid_bytes(&err.as_bytes()[offset..])
        }
    })?;
    if result.as_bytes().contains(&0) {
        return Err(invalid_bytes(&[0]));
    }
    Ok(result)
}

#[test]
fn byte_escapes_decode_together_and_consume_only_the_literal() {
    let chars: Vec<_> = r"E'\xe3\201\x82\uD83D\U0000DE00'::text".chars().collect();
    let mut pos = 2;
    assert_eq!(parse(&chars, &mut pos).unwrap(), "あ😀");
    assert_eq!(chars[pos..].iter().collect::<String>(), "::text");
}

#[test]
fn invalid_pair_points_to_the_next_escape() {
    let chars: Vec<_> = r"E'é\uD800\u0041'".chars().collect();
    let mut pos = 2;
    let error = parse(&chars, &mut pos).unwrap_err();
    assert_eq!(error.code, "42601");
    assert_eq!(error.position, Some(10));
}

#[test]
fn continuation_lookahead_preserves_the_next_token() {
    for gap in [" ", " -- comment", "\n/*comment*/ ", "\nE", "\nU&", "\n-"] {
        let mut cursor = 0;
        let chars: Vec<_> = format!("{gap}'x'").chars().collect();
        assert!(!continuation(&chars, &mut cursor));
        assert_eq!(cursor, 0);
    }
    for gap in ["\n", "--comment\r", "\t\n --comment\r\n ", "\r\n"] {
        let mut cursor = 0;
        let chars: Vec<_> = format!("{gap}'x'").chars().collect();
        assert!(continuation(&chars, &mut cursor));
        assert_eq!(&chars[cursor..], &['x', '\'']);
    }
}

#[test]
fn unicode_clause_preserves_original_character_spans() {
    let literal = "U&'é!00'\n'41!!' UESCAPE '!'";
    let tokens = super::tokenize(&format!("{literal}::text")).unwrap();
    assert_eq!(tokens.len(), 3);
    assert!(matches!(&tokens[0].kind, TokenKind::String(s) if s == "éA!"));
    assert_eq!(tokens[0].end, literal.chars().count());
    assert_eq!(tokens[1].position, tokens[0].end + 1);
}
