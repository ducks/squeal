use super::*;

// With UTF-8 and LC_CTYPE=C PostgreSQL treats high-bit characters as
// letters. Only ASCII punctuation separates words in this configuration.
fn word(c: char) -> bool {
    !c.is_ascii() || c.is_ascii_alphanumeric()
}

fn alphabetic(s: &str) -> bool {
    !s.bytes().any(|b| b.is_ascii_digit())
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn number_len(s: &str) -> usize {
    let mut tail = s.trim_start_matches(['-', '+']);
    tail = tail.trim_start_matches(|c: char| c.is_ascii_digit());
    while let Some(t) = tail.strip_prefix('.') {
        if !t.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            break;
        }
        tail = t.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    s.len() - tail.len()
}

pub(super) fn scan(mut text: &str) -> Result<Vec<(&str, i64)>> {
    let unsupported = || {
        SqlError::new(
            "0A000",
            "unsupported markup, path or dotted token in text search",
        )
    };
    if text.contains(['/', '<', '>']) {
        return Err(unsupported());
    }
    let mut words = Vec::new();
    while let Some(first) = text.chars().next() {
        let signed =
            matches!(first, '-' | '+') && text.as_bytes().get(1).is_some_and(u8::is_ascii_digit);
        if !word(first) && !signed {
            text = &text[first.len_utf8()..];
            continue;
        }
        if first.is_ascii_alphanumeric() {
            if let Some(n) = super::address::address(text) {
                words.push((&text[..n], if text[..n].contains('@') { 4 } else { 6 }));
                text = &text[n..];
                continue;
            }
        }
        let mut len = text.find(|c| !word(c)).unwrap_or(text.len());
        if signed || digits(&text[..len]) {
            len = number_len(text);
            let class = match text[..len].matches('.').count() {
                0 if signed => 21,
                0 => 22,
                1 => 20,
                _ => 8,
            };
            words.push((&text[..len], class));
        } else {
            while let Some(rest) = text[len..].strip_prefix('-') {
                let n = rest.find(|c| !word(c)).unwrap_or(rest.len());
                if n == 0 || digits(&rest[..n]) {
                    break;
                }
                len += 1 + n;
            }
            let token = &text[..len];
            let classify =
                |s: &str, part: bool| match (alphabetic(s), s.is_ascii(), part, s.contains('-')) {
                    (false, _, true, _) => 9,
                    (true, false, true, _) => 10,
                    (true, true, true, _) => 11,
                    (false, _, _, true) => 15,
                    (true, true, _, true) => 16,
                    (true, false, _, true) => 17,
                    (false, _, _, _) => 3,
                    (true, true, _, _) => 1,
                    (true, false, _, _) => 2,
                };
            words.push((token, classify(token, false)));
            if token.contains('-') {
                for part in token.split('-') {
                    words.push((part, classify(part, true)));
                }
            }
        }
        text = &text[len..];
        if text
            .strip_prefix('.')
            .and_then(|s| s.chars().next())
            .is_some_and(word)
        {
            return Err(unsupported());
        }
    }
    Ok(words)
}
