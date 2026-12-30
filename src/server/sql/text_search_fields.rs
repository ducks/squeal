mod advanced;
mod raw;
pub(super) use advanced::prefix;
mod replacement;
pub(super) use raw::replace_raw;
pub(super) mod search;
use super::types::{Result, SqlError};
pub(super) use replacement::regexp_replace;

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

#[derive(Clone, Copy)]
enum Atom {
    Literal(char),
    Dot,
    Digit,
    Word,
    Space,
    Previous(usize),
    Class { mask: u128, negated: bool },
}

impl Atom {
    fn accepts(&self, c: char) -> bool {
        match self {
            Self::Literal(literal) => *literal == c,
            Self::Dot => true,
            Self::Word => c.is_ascii_alphanumeric() || c == '_',
            Self::Digit => c.is_ascii_digit(),
            Self::Space => matches!(c, ' ' | '\t'..='\r'),
            Self::Previous(_) => unreachable!("backreference requires a replacement scan"),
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
    // Split to an alternative and skip the remaining alternatives on success.
    Choice(usize),
    Jump(usize),
}

impl Term {
    fn empty_prefix(&self, state: &[bool], i: usize) -> bool {
        match self {
            Self::Consume(_, repeat) => matches!(repeat, Some('*' | '?')) && state[i],
            Self::Choice(_) | Self::Jump(_) => {
                unreachable!("only reverse scans compile alternatives")
            }
            Self::Boundary | Self::Open(_) => state[i],
            Self::Close(before) => state[i] || state[*before],
        }
    }
}

struct Branch {
    start: bool,
    end: bool,
    terms: Vec<Term>,
    captures: Vec<(usize, usize)>,
}

fn branch(pattern: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Result<Branch> {
    parse_branch(pattern, None)
}

// Parse bounds once for atoms and groups. Reject invalid counts before
// deciding whether the requested repetition can be represented.
fn repetition(pattern: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Result<usize> {
    let invalid = || {
        SqlError::new(
            "2201B",
            "invalid regular expression: invalid repetition count(s)",
        )
    };
    let unsupported = || SqlError::new("0A000", "unsupported regular expression syntax");
    let number = |pattern: &mut std::iter::Peekable<std::str::Chars<'_>>| -> Result<usize> {
        if !pattern.peek().is_some_and(char::is_ascii_digit) {
            return Err(unsupported());
        }
        let mut n = 0;
        while let Some(c) = pattern.next_if(char::is_ascii_digit) {
            n = n * 10 + (c as usize - '0' as usize);
            if n > 255 {
                return Err(invalid());
            }
        }
        Ok(n)
    };
    let min = number(pattern)?;
    let max = if pattern.next_if_eq(&',').is_some() {
        number(pattern)?
    } else {
        min
    };
    if pattern.next_if_eq(&'}').is_none() {
        return Err(unsupported());
    }
    if max < min {
        return Err(invalid());
    }
    if min != max {
        return Err(unsupported());
    }
    Ok(min)
}

fn parse_branch(
    pattern: &mut std::iter::Peekable<std::str::Chars<'_>>,
    capture_base: Option<usize>,
) -> Result<Branch> {
    let mut captures = Vec::new();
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
    while let Some(c) =
        pattern.next_if(|c| *c != '|' || (capture_base.is_some() && !groups.is_empty()))
    {
        let atom = match c {
            '$' if groups.is_empty() && matches!(pattern.peek(), None | Some('|')) => {
                end = true;
                continue;
            }
            '(' => {
                let group = if pattern.next_if_eq(&'?').is_some() {
                    if capture_base.is_none() || pattern.next_if_eq(&':').is_none() {
                        return Err(unsupported());
                    }
                    None
                } else {
                    captures.push((terms.len(), usize::MAX));
                    Some(captures.len() - 1)
                };
                groups.push((group, terms.len(), terms.len() + 1, Vec::new()));
                terms.push(Term::Boundary);
                if capture_base.is_some() {
                    terms.push(Term::Boundary);
                }
                continue;
            }
            '|' => {
                let (_, _, choice, jumps) = groups.last_mut().ok_or_else(unbalanced)?;
                terms[*choice] = Term::Choice(terms.len() + 1);
                jumps.push(terms.len());
                terms.push(Term::Jump(0));
                *choice = terms.len();
                terms.push(Term::Boundary);
                continue;
            }
            ')' => {
                let (group, before, _, jumps) = groups.pop().ok_or_else(unbalanced)?;
                for jump in jumps {
                    terms[jump] = Term::Jump(terms.len());
                }
                if let Some(index) = group {
                    captures[index].1 = terms.len();
                }
                if capture_base.is_some() && pattern.next_if_eq(&'{').is_some() {
                    repetition(pattern)?;
                    return Err(unsupported());
                }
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
                Some('s') if capture_base.is_some() => Atom::Space,
                Some(digit @ '1'..='9') => {
                    let base = capture_base.ok_or_else(unsupported)?;
                    // A fixed-width group followed by fixed-width terms has
                    // a constant distance to its backreference at every start.
                    let reference = (digit as usize - '1' as usize).checked_sub(base);
                    let Some(&(open, close)) = reference.and_then(|n| captures.get(n)) else {
                        return Err(unsupported());
                    };
                    if close == usize::MAX
                        || matches!(pattern.peek(), Some('+' | '?' | '*' | '{' | '0'..='9'))
                    {
                        return Err(unsupported());
                    }
                    let width = |slice: &[Term]| -> Result<usize> {
                        slice.iter().try_fold(0, |n, t| match t {
                            Term::Consume(_, None) => Ok(n + 1),
                            Term::Boundary => Ok(n),
                            _ => Err(unsupported()),
                        })
                    };
                    let distance = width(&terms[open..])?;
                    let count = width(&terms[open..close])?;
                    replacement::expand(&mut terms, Atom::Previous(distance), count)?;
                    continue;
                }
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
        if capture_base.is_some() && pattern.next_if_eq(&'{').is_some() {
            let n = repetition(pattern)?;
            replacement::expand(&mut terms, atom, n)?;
            continue;
        }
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
    Ok(Branch {
        start,
        end,
        terms,
        captures,
    })
}

pub(super) fn matches(text: &str, pattern: &str) -> Result<bool> {
    if pattern.len() > MAX_PATTERN {
        return Err(SqlError::new(
            "2201B",
            "invalid regular expression: regular expression is too complex",
        ));
    }
    match simple_matches(text, pattern) {
        Err(e) if e.code == "0A000" => {
            if text.len() > 256 * 1024 {
                return Err(SqlError::new(
                    "54000",
                    "regular expression work limit exceeded",
                ));
            }
            let chars: Vec<_> = text.char_indices().collect();
            let mut hits = vec![replacement::Hit::<0>::empty(); text.len() + 1];
            advanced::scan(pattern, &chars, Default::default(), 0, &mut hits, true)?;
            Ok(hits.iter().any(|hit| hit.end != 0))
        }
        result => result,
    }
}

fn simple_matches(text: &str, pattern: &str) -> Result<bool> {
    let mut pattern = pattern.chars().peekable();
    let Branch {
        start, end, terms, ..
    } = branch(&mut pattern)?;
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
    match simple_substring(text, pattern) {
        Err(e) if e.code == "0A000" => {
            let chars: Vec<_> = text.char_indices().collect();
            let mut hits = vec![replacement::Hit::<2>::empty(); text.len() + 1];
            let groups = advanced::scan(pattern, &chars, Default::default(), 0, &mut hits, true)?;
            let found = hits.into_iter().enumerate().find(|(_, hit)| hit.end != 0);
            Ok(found.and_then(|(start, hit)| {
                let range = if groups == 0 {
                    Some(start..hit.end as usize - 1)
                } else {
                    hit.capture(0)
                };
                range.map(|r| text[r].to_owned())
            }))
        }
        result => result,
    }
}

fn simple_substring(text: &str, pattern: &str) -> Result<Option<String>> {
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
    let mut longest = vec![replacement::Hit::<0>::empty(); text.len() + 1];
    let chars: Vec<_> = text.char_indices().collect();
    replacement::endpoints(
        &chars,
        text.len(),
        matcher,
        0,
        Default::default(),
        &mut longest,
    );
    let Some((start, hit)) = longest
        .into_iter()
        .enumerate()
        .find(|(_, hit)| hit.end != 0)
    else {
        return Ok(None);
    };
    let mut chars = text[start..hit.end as usize - 1].chars();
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

#[test]
fn explicit_scope_and_work_limits() {
    for pattern in ["[[:alpha:]]", "(?i)x"] {
        assert_eq!(matches("x", pattern).unwrap_err().code, "0A000");
    }
    assert_eq!(matches("x", r"\1").unwrap_err().code, "2201B");
    for pattern in ["x|b", "(x)+", "x+?", "x{1}"] {
        assert!(matches("x", pattern).unwrap());
    }
    assert!(!matches("x", "x{2}").unwrap());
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
            regexp_replace(&input, &pattern, &to, "g", 1, None)
                .unwrap_err()
                .code,
            "54000"
        );
    }
}

#[test]
fn optional_groups_are_iterative_and_bounded() {
    assert!(matches("ab", "^((a)?b)$").unwrap());
    assert!(!matches("a", "^((a)?b)$").unwrap());
    assert_eq!(
        regexp_replace("aba", "(ab)", "X", "g", 1, None).unwrap(),
        "Xa"
    );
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
