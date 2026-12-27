// The default parser consumes an exponent before trying a host or email.
fn exponent_prefix(text: &str) -> bool {
    let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
    rest.len() != text.len()
        && rest.strip_prefix(['e', 'E']).is_some_and(|tail| {
            tail.trim_start_matches(['+', '-'])
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_digit)
        })
}

fn components(text: &str, separators: &[char]) -> bool {
    text.split(separators)
        .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
}

pub(super) fn address(text: &str) -> Option<usize> {
    const MAX_HOST: usize = 253;
    const MAX_LOCAL: usize = 64;
    let length = text
        .bytes()
        .take(MAX_HOST + MAX_LOCAL + 2)
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'.' | b'_' | b'-'))
        .count();
    let candidate = text[..length].strip_suffix('.').unwrap_or(&text[..length]);
    let tail = &text[length..];
    if let Some(next) = tail.as_bytes().first() {
        let punctuation = b",;!?()[]{}\"'".contains(next);
        let colon = *next == b':' && !tail.as_bytes().get(1).is_some_and(u8::is_ascii_digit);
        if !next.is_ascii_whitespace() && !punctuation && !colon {
            return None;
        }
    }
    let host = if let Some((local, host)) = candidate.split_once('@') {
        if local.len() > MAX_LOCAL || exponent_prefix(local) || !components(local, &['.', '_', '-'])
        {
            return None;
        }
        host
    } else {
        candidate
    };
    let (labels, suffix) = host.rsplit_once('.')?;
    if host.len() > MAX_HOST
        || exponent_prefix(host)
        || !(2..=63).contains(&suffix.len())
        || !suffix.bytes().all(|b| b.is_ascii_alphabetic())
        || !labels
            .split('.')
            .all(|label| label.len() <= 63 && components(label, &['-']))
    {
        return None;
    }
    Some(candidate.len())
}

#[test]
fn addresses_require_complete_tokens() {
    for token in [
        "example.org",
        "a.b.co.uk",
        "Test_user-2@my-site.io",
        "j.doe@example.org",
    ] {
        for end in ["", " here", ".", ". End", "!", ")", ",next"] {
            assert_eq!(address(&format!("{token}{end}")), Some(token.len()));
        }
    }
    for text in [
        "foo..org",
        "a@b",
        "a@@b.org",
        "a@foo.org/path",
        "user@example.net:12",
        "host.net..more",
        "x@y.com.x",
        "1e2.net",
        "alice@1e2.net",
        "a..b@example.org",
        "a.-b.org",
        "a--b.com",
        "a@b-.net",
        "host.net+suffix",
        "host.neté",
        "example.org/slug",
        "a+b@example.com",
        "x.12",
        "123.45",
        "x.y",
    ] {
        assert_eq!(address(text), None, "{text}");
    }
    assert_eq!(address(&format!("{}.net", "a".repeat(64))), None);
    assert_eq!(address(&format!("{}@example.net", "a".repeat(65))), None);
}
