use super::types::{Result, SqlError};

const MAX_STEPS: usize = 4 * 1024 * 1024;

fn invalid_escape() -> SqlError {
    SqlError::new("22025", "LIKE pattern must not end with escape character")
}

// SQL ESCAPE rewrites the pattern before any ILIKE case conversion.
// A trailing escape is retained: its error depends on how far matching gets.
pub(super) fn normalize<T: Eq + Copy + From<u8>, R: Default + Extend<T> + AsRef<[u8]>>(
    pattern: impl Iterator<Item = T>,
    mut escape: impl Iterator<Item = T>,
) -> Result<R> {
    let marker = escape.next();
    if escape.next().is_some() {
        return Err(SqlError::new("22025", "invalid escape string")
            .hint("Escape string must be empty or one character."));
    }
    let slash = T::from(b'\\');
    let mut result = R::default();
    let mut quoted = false;
    for unit in pattern {
        if !quoted && Some(unit) == marker {
            result.extend([slash]);
            quoted = true;
        } else {
            if !quoted && unit == slash {
                result.extend([slash]);
            }
            result.extend([unit]);
            quoted = false;
        }
        if result.as_ref().len() > 32 * 1024 * 1024 {
            return Err(SqlError::new(
                "54000",
                "escaped pattern exceeds 32 MiB limit",
            ));
        }
    }
    Ok(result)
}

pub(super) fn matches(text: &str, pattern: &str) -> Result<bool> {
    wildcard(text.chars(), pattern.chars())
}

pub(super) fn matches_bytes(text: &[u8], pattern: &[u8]) -> Result<bool> {
    // A one-to-one mapping preserves arbitrary bytes, including NUL.
    wildcard(
        text.iter().copied().map(char::from),
        pattern.iter().copied().map(char::from),
    )
}

fn wildcard<I: Iterator<Item = char> + Clone>(text: I, pattern: I) -> Result<bool> {
    let mut text = text.peekable();
    let mut pattern = pattern.peekable();
    let mut retry = None;
    // Remember only the latest %. Earlier matches can stay fixed because this
    // wildcard can absorb any extra characters. Bound repeated suffix probes.
    for _ in 0..MAX_STEPS {
        if text.peek().is_none() {
            return Ok(pattern.all(|c| c == '%'));
        }
        match pattern.next() {
            Some('%') => {
                // PostgreSQL consumes adjacent wildcards before checking for
                // a dangling escape, even when the last _ exhausts the input.
                while matches!(pattern.peek(), Some('%' | '_')) {
                    if pattern.next() == Some('_') && text.next().is_none() {
                        return Ok(false);
                    }
                }
                let mut probe = pattern.clone();
                match probe.next() {
                    None => return Ok(true),
                    Some('\\') if probe.next().is_none() => return Err(invalid_escape()),
                    _ => retry = Some((text.clone(), pattern.clone())),
                }
                continue;
            }
            Some('_') => {
                text.next();
                continue;
            }
            Some(c) => {
                let literal = if c == '\\' {
                    pattern.next().ok_or_else(invalid_escape)?
                } else {
                    c
                };
                if text.next() == Some(literal) {
                    continue;
                }
            }
            None => {}
        }
        let Some((candidate, suffix)) = &mut retry else {
            return Ok(false);
        };
        candidate.next();
        text = candidate.clone();
        pattern = suffix.clone();
    }
    Err(SqlError::new("54000", "LIKE match work limit exceeded"))
}

#[test]
fn wildcards_advance_by_character() {
    for (text, pattern, expected) in [
        ("a雪é", "a_é", true),
        ("a\u{301}", "_", false),
        ("a%b", r"%\%_", true),
        ("é_雪", r"%\_雪", true),
        ("a\\", r"_\\", true),
        ("abababz", "%ab%abz", true),
        ("abababz", "%ab%ab", false),
        ("abcd", "%__%__%", true),
        ("abc", "%__%__%", false),
        ("", "%", true),
        ("a", "a\\", false),
    ] {
        assert_eq!(
            matches(text, pattern).unwrap(),
            expected,
            "{text:?} {pattern:?}"
        );
    }
    assert_eq!(matches("a", "%_\\").unwrap_err().code, "22025");
}

#[test]
fn repeated_wildcard_probes_are_bounded() {
    let pattern = format!("%{}b", "a".repeat(2048));
    assert_eq!(
        matches(&"a".repeat(5000), &pattern).unwrap_err().code,
        "54000"
    );
}
