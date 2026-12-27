use super::types::{Result, SqlError};

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_STEPS: usize = 4 * 1024 * 1024;
const MAX_PATTERN: usize = 4096;

pub(super) fn replace(text: String, from: &str, to: &str) -> Result<String> {
    if from.is_empty() || from == to {
        return Ok(text);
    }
    if let Some(growth) = to.len().checked_sub(from.len()) {
        let extra = growth.saturating_mul(text.matches(from).count());
        if text.len().saturating_add(extra) > MAX_BYTES {
            return Err(SqlError::new("54000", "replacement result too large"));
        }
    }
    Ok(text.replace(from, to))
}

enum Atom {
    Literal(char),
    Dot,
    Digit,
}

impl Atom {
    fn accepts(&self, c: char) -> bool {
        match self {
            Self::Literal(literal) => *literal == c,
            Self::Dot => true,
            Self::Digit => c.is_ascii_digit(),
        }
    }
}

pub(super) fn matches(text: &str, pattern: &str) -> Result<bool> {
    if pattern.len() > MAX_PATTERN {
        return Err(SqlError::new("54000", "regular expression too long"));
    }
    let mut pattern = pattern.chars().peekable();
    let start = pattern.next_if_eq(&'^').is_some();
    let mut end = false;
    let mut terms = Vec::new();
    let unsupported = || SqlError::new("0A000", "unsupported regular expression syntax");
    while let Some(c) = pattern.next() {
        let atom = match c {
            '$' if pattern.peek().is_none() => {
                end = true;
                break;
            }
            '.' => Atom::Dot,
            '\\' => match pattern.next() {
                Some('d') => Atom::Digit,
                Some(escaped) if !escaped.is_alphanumeric() => Atom::Literal(escaped),
                Some(_) => return Err(unsupported()),
                None => {
                    return Err(SqlError::new(
                        "2201B",
                        "invalid regular expression: invalid escape \\ sequence",
                    ));
                }
            },
            '^' | '$' | '(' | ')' | '[' | ']' | '{' | '}' | '|' => return Err(unsupported()),
            '*' | '+' | '?' => {
                return Err(SqlError::new(
                    "2201B",
                    "invalid regular expression: quantifier operand invalid",
                ));
            }
            _ => Atom::Literal(c),
        };
        let repeat = pattern.next_if(|c| matches!(c, '+' | '*' | '?'));
        if repeat.is_some() && pattern.peek() == Some(&'?') {
            return Err(unsupported());
        }
        terms.push((atom, repeat));
    }
    if terms.len().saturating_mul(text.len()) > MAX_STEPS {
        return Err(SqlError::new(
            "54000",
            "regular expression match work limit exceeded",
        ));
    }

    // State i means the first i terms match a suffix ending at the current
    // character. Keep the previous diagonal to advance without backtracking.
    let mut state = vec![true];
    for (_, repeat) in &terms {
        state.push(state[state.len() - 1] && matches!(repeat, Some('*' | '?')));
    }
    for c in text.chars() {
        if !end && state[terms.len()] {
            return Ok(true);
        }
        let mut prev = state[0];
        state[0] = !start;
        for (i, (atom, repeat)) in terms.iter().enumerate() {
            let same = state[i + 1];
            let skip = matches!(repeat, Some('*' | '?')) && state[i];
            let more = matches!(repeat, Some('*' | '+')) && same;
            state[i + 1] = skip || (prev || more) && atom.accepts(c);
            prev = same;
        }
    }
    Ok(state[terms.len()])
}

#[test]
fn explicit_scope_and_work_limits() {
    for pattern in ["[a-z]", "a|b", "(x)", r"\1", "a+?", "x{2}"] {
        assert_eq!(matches("x", pattern).unwrap_err().code, "0A000");
    }
    assert_eq!(
        matches(&"a".repeat(8192), &"a*".repeat(1024))
            .unwrap_err()
            .code,
        "54000"
    );
    assert_eq!(
        replace("a".repeat(8192), "a", &"x".repeat(8192))
            .unwrap_err()
            .code,
        "54000"
    );
}
