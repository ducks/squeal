use super::types::{Result, SqlError};

const MAX_STEPS: usize = 4 * 1024 * 1024;

fn invalid_escape() -> SqlError {
    SqlError::new("22025", "LIKE pattern must not end with escape character")
}

pub(super) fn matches(text: &str, pattern: &str) -> Result<bool> {
    let mut text = text.chars();
    let mut pattern = pattern.chars();
    let mut retry = None;
    // Remember only the latest %. Earlier matches can stay fixed because this
    // wildcard can absorb any extra characters. Bound repeated suffix probes.
    for _ in 0..MAX_STEPS {
        if text.as_str().is_empty() {
            return Ok(pattern.all(|c| c == '%'));
        }
        match pattern.next() {
            Some('%') => {
                // PostgreSQL consumes adjacent wildcards before checking for
                // a dangling escape, even when the last _ exhausts the input.
                while pattern.as_str().starts_with(['%', '_']) {
                    if pattern.next() == Some('_') && text.next().is_none() {
                        return Ok(false);
                    }
                }
                match pattern.as_str() {
                    "" => return Ok(true),
                    "\\" => return Err(invalid_escape()),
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
