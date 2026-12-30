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
    Class { mask: u128, negated: bool },
}

impl Atom {
    fn accepts(&self, c: char) -> bool {
        match self {
            Self::Literal(literal) => *literal == c,
            Self::Dot => true,
            Self::Digit => c.is_ascii_digit(),
            Self::Class { mask, negated } => {
                (c.is_ascii() && mask & (1u128 << (c as u32)) != 0) != *negated
            }
        }
    }
}

fn bracket(pattern: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Result<Atom> {
    let negated = pattern.next_if_eq(&'^').is_some();
    let mut mask = 0u128;
    let unbalanced = || {
        SqlError::new(
            "2201B",
            "invalid regular expression: brackets [] not balanced",
        )
    };
    let invalid = || {
        SqlError::new(
            "2201B",
            "invalid regular expression: invalid character range",
        )
    };
    let ascii = |c: char| {
        if c.is_ascii() && !matches!(c, '[' | '\\') {
            Ok(c as u8)
        } else {
            Err(SqlError::new(
                "0A000",
                "unsupported regular expression bracket syntax",
            ))
        }
    };
    loop {
        let c = pattern.next().ok_or_else(unbalanced)?;
        // An initial ] belongs to the class. A hyphen is literal at either edge.
        if c == ']' && mask != 0 {
            return Ok(Atom::Class { mask, negated });
        }
        if c == '-' && mask != 0 && pattern.peek() != Some(&']') {
            return Err(invalid());
        }
        let lo = ascii(c)?;
        let mut hi = lo;
        if pattern.next_if_eq(&'-').is_some() {
            if pattern.peek() == Some(&']') {
                mask |= 1u128 << b'-';
            } else {
                hi = ascii(pattern.next().ok_or_else(unbalanced)?)?;
                if hi < lo {
                    return Err(invalid());
                }
            }
        }
        for byte in lo..=hi {
            mask |= 1u128 << byte;
        }
    }
}

// Group boundaries consume no input. Each stores the state on the
// opposite side so either scan direction can skip the whole group.
enum Term {
    Consume(Atom, Option<char>),
    Boundary,
    Open(usize),
    Close(usize),
}

impl Term {
    fn empty_prefix(&self, state: &[bool], i: usize) -> bool {
        match self {
            Self::Consume(_, repeat) => matches!(repeat, Some('*' | '?')) && state[i],
            Self::Boundary | Self::Open(_) => state[i],
            Self::Close(before) => state[i] || state[*before],
        }
    }
}

struct Branch {
    start: bool,
    end: bool,
    terms: Vec<Term>,
}

fn branch(pattern: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Result<Branch> {
    let start = pattern.next_if_eq(&'^').is_some();
    let mut end = false;
    let mut terms = Vec::new();
    let mut groups = Vec::new();
    let unbalanced = || {
        SqlError::new(
            "2201B",
            "invalid regular expression: parentheses () not balanced",
        )
    };
    let unsupported = || SqlError::new("0A000", "unsupported regular expression syntax");
    while let Some(c) = pattern.next_if(|c| *c != '|') {
        let atom = match c {
            '$' if matches!(pattern.peek(), None | Some('|')) => {
                end = true;
                continue;
            }
            '(' => {
                if pattern.peek() == Some(&'?') {
                    return Err(unsupported());
                }
                groups.push(terms.len());
                terms.push(Term::Boundary);
                continue;
            }
            ')' => {
                let before = groups.pop().ok_or_else(unbalanced)?;
                let optional = pattern.next_if_eq(&'?').is_some();
                if pattern.peek() == Some(&'?')
                    || (!optional && matches!(pattern.peek(), Some('+' | '*' | '{')))
                {
                    return Err(unsupported());
                }
                if optional {
                    terms[before] = Term::Open(terms.len() + 1);
                    terms.push(Term::Close(before));
                } else {
                    terms.push(Term::Boundary);
                }
                continue;
            }
            '.' => Atom::Dot,
            '[' => bracket(pattern)?,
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
            '^' | '$' | ']' | '{' | '}' => return Err(unsupported()),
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
        terms.push(Term::Consume(atom, repeat));
    }
    if !groups.is_empty() {
        if pattern.peek() == Some(&'|') {
            return Err(unsupported());
        }
        return Err(unbalanced());
    }
    Ok(Branch { start, end, terms })
}

pub(super) fn matches(text: &str, pattern: &str) -> Result<bool> {
    if pattern.len() > MAX_PATTERN {
        return Err(SqlError::new("54000", "regular expression too long"));
    }
    let mut pattern = pattern.chars().peekable();
    let Branch { start, end, terms } = branch(&mut pattern)?;
    if pattern.peek().is_some() {
        return Err(SqlError::new(
            "0A000",
            "unsupported regular expression syntax",
        ));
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
    for (i, term) in terms.iter().enumerate() {
        state.push(term.empty_prefix(&state, i));
    }
    for c in text.chars() {
        if !end && state[terms.len()] {
            return Ok(true);
        }
        let mut prev = state[0];
        state[0] = !start;
        for (i, term) in terms.iter().enumerate() {
            let same = state[i + 1];
            let mut next = term.empty_prefix(&state, i);
            if let Term::Consume(atom, repeat) = term {
                let more = matches!(repeat, Some('*' | '+')) && same;
                next |= (prev || more) && atom.accepts(c);
            }
            state[i + 1] = next;
            prev = same;
        }
    }
    Ok(state[terms.len()])
}

// Scan backwards so each possible start gets the longest matching endpoint
// in one pass. Encode an endpoint as its byte offset plus one, reserving zero
// for no match. This distinguishes an empty match at offset zero.
fn endpoints(text: &str, branch: Branch, longest: &mut [usize]) {
    let Branch { start, end, terms } = branch;
    let mut state = vec![0; terms.len() + 1];
    for (offset, ch) in text
        .char_indices()
        .map(|(i, c)| (i, Some(c)))
        .chain([(text.len(), None)])
        .rev()
    {
        let mut diagonal = state[terms.len()];
        state[terms.len()] = if !end || ch.is_none() { offset + 1 } else { 0 };
        for (i, term) in terms.iter().enumerate().rev() {
            let same = state[i];
            state[i] = match term {
                Term::Open(after) => state[i + 1].max(state[*after]),
                Term::Boundary | Term::Close(_) => state[i + 1],
                Term::Consume(atom, repeat) => {
                    let mut next = if matches!(repeat, Some('*' | '?')) {
                        state[i + 1]
                    } else {
                        0
                    };
                    if ch.is_some_and(|c| atom.accepts(c)) {
                        next = next.max(diagonal);
                        if matches!(repeat, Some('*' | '+')) {
                            next = next.max(same);
                        }
                    }
                    next
                }
            };
            diagonal = same;
        }
        if !start || offset == 0 {
            longest[offset] = longest[offset].max(state[0]);
        }
    }
}

// A required group with fixed-width context can be sliced from the longest
// match without changing the endpoint automaton used for replacement.
pub(super) fn substring(text: &str, pattern: &str) -> Result<Option<String>> {
    if pattern.len() > MAX_PATTERN
        || text.len() > 256 * 1024
        || (pattern.len() + 1).saturating_mul(text.len() + 1) > MAX_STEPS
    {
        return Err(SqlError::new(
            "54000",
            "regular expression match work limit exceeded",
        ));
    }
    let mut pattern = pattern.chars().peekable();
    let matcher = branch(&mut pattern)?;
    let unsupported = || SqlError::new("0A000", "unsupported substring capture shape");
    if pattern.peek().is_some() {
        return Err(unsupported());
    }
    let mut optional_missing = false;
    let mut marks = matcher.terms.iter().enumerate().filter_map(|(i, term)| {
        matches!(term, Term::Boundary | Term::Open(_) | Term::Close(_)).then_some(i)
    });
    let (prefix, suffix) = match (marks.next(), marks.next(), marks.next()) {
        (None, None, None) => (0, 0),
        (Some(a), Some(b), None)
            if matcher.terms[..a]
                .iter()
                .chain(&matcher.terms[b + 1..])
                .all(|term| matches!(term, Term::Consume(_, None))) =>
        {
            // With fixed-width context, an empty slice means an optional
            // capture was skipped unless the group can itself match empty.
            optional_missing = matches!(matcher.terms[a], Term::Open(_))
                && matcher.terms[a + 1..b]
                    .iter()
                    .any(|t| matches!(t, Term::Consume(_, None | Some('+'))));
            (a, matcher.terms.len() - b - 1)
        }
        _ => return Err(unsupported()),
    };
    let mut longest = vec![0; text.len() + 1];
    endpoints(text, matcher, &mut longest);
    let Some((start, end)) = longest.into_iter().enumerate().find(|(_, end)| *end != 0) else {
        return Ok(None);
    };
    let mut chars = text[start..end - 1].chars();
    if prefix > 0 {
        chars.nth(prefix - 1);
    }
    if suffix > 0 {
        chars.nth_back(suffix - 1);
    }
    if optional_missing && chars.as_str().is_empty() {
        return Ok(None);
    }
    Ok(Some(chars.as_str().to_owned()))
}

pub(super) fn regexp_replace(text: &str, pattern: &str, to: &str, flags: &str) -> Result<String> {
    let mut global = false;
    for flag in flags.chars() {
        match flag {
            'g' => global = true,
            'c' | 's' | 't' => (),
            'b' | 'e' | 'i' | 'm' | 'n' | 'p' | 'q' | 'w' | 'x' => {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported regular expression option",
                ));
            }
            _ => {
                return Err(SqlError::new(
                    "22023",
                    format!("invalid regular expression option: \"{flag}\""),
                ));
            }
        }
    }
    if pattern.len() > MAX_PATTERN
        || text.len() > 256 * 1024
        || (pattern.len() + 1).saturating_mul(text.len() + 1) > MAX_STEPS
    {
        return Err(SqlError::new(
            "54000",
            "regular expression replacement limit exceeded",
        ));
    }

    if to.contains('\\') {
        if global {
            return Err(SqlError::new(
                "0A000",
                "global replacement escapes are unsupported",
            ));
        }
        return replace_captures(text, pattern, to);
    }
    let mut pattern = pattern.chars().peekable();
    let mut longest = vec![0; text.len() + 1];
    loop {
        endpoints(text, branch(&mut pattern)?, &mut longest);
        if pattern.next_if_eq(&'|').is_none() {
            break;
        }
    }

    let mut result = String::new();
    let mut copied = 0;
    // Advance a character even after an empty match, leaving it for the
    // next copy. Nonempty matches consume all intervening starts.
    for i in text.char_indices().map(|(i, _)| i).chain([text.len()]) {
        if i < copied || longest[i] == 0 {
            continue;
        }
        if result.len() + (i - copied) + to.len() > MAX_BYTES {
            return Err(SqlError::new("54000", "replacement result too large"));
        }
        result.push_str(&text[copied..i]);
        result.push_str(to);
        copied = longest[i] - 1;
        if !global {
            break;
        }
    }
    if result.len() + text.len() - copied > MAX_BYTES {
        return Err(SqlError::new("54000", "replacement result too large"));
    }
    result.push_str(&text[copied..]);
    Ok(result)
}

fn replace_captures(text: &str, pattern: &str, to: &str) -> Result<String> {
    // Restrict the capture engine to a single greedy branch in the C locale.
    let unsupported = || SqlError::new("0A000", "unsupported capture replacement syntax");
    let mut chars = pattern.chars().peekable();
    branch(&mut chars)?;
    if chars.next().is_some()
        || !text.is_ascii()
        || !pattern.is_ascii()
        || ["&&", "~~", "--"].iter().any(|s| pattern.contains(s))
    {
        return Err(unsupported());
    }
    let re = regex::RegexBuilder::new(pattern)
        .dot_matches_new_line(true)
        .size_limit(MAX_STEPS)
        .build()
        .map_err(|_| unsupported())?;
    let Some(groups) = re.captures(text) else {
        return Ok(text.to_owned());
    };
    let matched = groups.get(0).unwrap();
    let mut result = String::from(&text[..matched.start()]);
    let mut replacement = to.chars();
    while let Some(c) = replacement.next() {
        if c == '\\' {
            match replacement.next() {
                Some(n @ '1'..='9') => {
                    if let Some(v) = groups.get(n as usize - '0' as usize) {
                        result.push_str(v.as_str())
                    }
                }
                Some('&') => result.push_str(matched.as_str()),
                Some('\\') => result.push('\\'),
                _ => return Err(unsupported()),
            }
        } else {
            result.push(c);
        }
        if result.len() + text.len() - matched.end() > MAX_BYTES {
            return Err(SqlError::new("54000", "replacement result too large"));
        }
    }
    result.push_str(&text[matched.end()..]);
    Ok(result)
}

#[test]
fn explicit_scope_and_work_limits() {
    for pattern in ["[[:alpha:]]", "a|b", "(x)+", r"\1", "a+?", "x{2}"] {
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

#[test]
fn regexp_replace_limits() {
    for (input, pattern, to) in [
        ("a".repeat(256 * 1024 + 1), "x".into(), "x".into()),
        ("a".repeat(8192), "a*".repeat(1024), "x".into()),
        ("a".repeat(8192), "a".into(), "x".repeat(8192)),
    ] {
        assert_eq!(
            regexp_replace(&input, &pattern, &to, "g").unwrap_err().code,
            "54000"
        );
    }
}

#[test]
fn optional_groups_are_iterative_and_bounded() {
    assert!(matches("ab", "^((a)?b)$").unwrap());
    assert!(!matches("a", "^((a)?b)$").unwrap());
    assert_eq!(regexp_replace("aba", "(ab)", "X", "g").unwrap(), "Xa");
    let nested = format!("{}a{}", "(".repeat(1300), ")?".repeat(1300));
    assert!(matches("a", &nested).unwrap());
    assert!(matches("", &nested).unwrap());
    let ambiguous = format!("^{}b$", "(aa)?".repeat(500));
    assert!(matches(&format!("{}b", "a".repeat(800)), &ambiguous).unwrap());
    assert!(!matches(&format!("{}b", "a".repeat(801)), &ambiguous).unwrap());
    assert_eq!(
        matches(&"a".repeat(4096), &ambiguous).unwrap_err().code,
        "54000"
    );
}
