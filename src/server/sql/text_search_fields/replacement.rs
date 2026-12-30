use super::{
    Atom, Branch, MAX_BYTES, MAX_PATTERN, MAX_STEPS, Result, SqlError, Term, parse_branch,
};

fn limit() -> SqlError {
    SqlError::new("54000", "regular expression replacement limit exceeded")
}

pub(super) fn expand(terms: &mut Vec<Term>, atom: Atom, count: usize) -> Result<()> {
    if terms.len() + count > MAX_PATTERN {
        return Err(limit());
    }
    terms.extend((0..count).map(|_| Term::Consume(atom, None)));
    Ok(())
}

// Offsets are bounded by the input limit. Zero as an endpoint means no
// match, so store the byte after the end plus one. Capture offsets are plain
// bytes. A skipped group and an empty group both substitute an empty string.
#[derive(Clone, Copy)]
pub(super) struct Hit<const N: usize> {
    pub(super) end: u32,
    marks: [u32; N],
}

impl<const N: usize> Hit<N> {
    pub(super) fn empty() -> Self {
        Self {
            end: 0,
            marks: [0; N],
        }
    }
    fn prefer(self, other: Self) -> Self {
        if self.end >= other.end { self } else { other }
    }
}

fn accepts(atom: &Atom, chars: &[(usize, char)], index: usize, insensitive: bool) -> bool {
    let Some(&(_, c)) = chars.get(index) else {
        return false;
    };
    if let Atom::Previous(distance) = atom {
        return index.checked_sub(*distance).is_some_and(|prev| {
            let old = chars[prev].1;
            if insensitive {
                old.eq_ignore_ascii_case(&c)
            } else {
                old == c
            }
        });
    }
    if !insensitive || !c.is_ascii_alphabetic() {
        return atom.accepts(c);
    }
    let lower = atom.accepts(c.to_ascii_lowercase());
    let upper = atom.accepts(c.to_ascii_uppercase());
    if matches!(atom, Atom::Class { negated: true, .. }) {
        lower && upper
    } else {
        lower || upper
    }
}

// Scan backwards. Each cell carries the longest reachable endpoint plus
// the winning path's group offsets. Prefer consuming transitions on ties,
// including participation in optional groups. No recursive backtracking.
pub(super) fn endpoints<const N: usize>(
    chars: &[(usize, char)],
    len: usize,
    branch: Branch,
    base: usize,
    insensitive: bool,
    longest: &mut [Hit<N>],
) {
    let Branch {
        start,
        end,
        terms,
        captures,
    } = branch;
    let mut markers = vec![None; terms.len()];
    for (group, (open, close)) in (base..N / 2).zip(captures) {
        markers[open] = Some(2 * group);
        markers[close] = Some(2 * group + 1);
    }
    let mut state = vec![Hit::empty(); terms.len() + 1];
    for index in (0..=chars.len()).rev() {
        let offset = chars.get(index).map_or(len, |c| c.0);
        let mut diagonal = state[terms.len()];
        state[terms.len()] = Hit::empty();
        if !end || index == chars.len() {
            state[terms.len()].end = offset as u32 + 1;
        }
        for (i, term) in terms.iter().enumerate().rev() {
            let same = state[i];
            let mut next = state[i + 1];
            if let Some(slot) = markers[i] {
                next.marks[slot] = offset as u32;
            }
            state[i] = match term {
                Term::Open(after) => next.prefer(state[*after]),
                Term::Boundary | Term::Close(_) => next,
                Term::Consume(atom, repeat) => {
                    let mut best = if matches!(repeat, Some('*' | '?')) {
                        next
                    } else {
                        Hit::empty()
                    };
                    if accepts(atom, chars, index, insensitive) {
                        best = diagonal.prefer(best);
                        if matches!(repeat, Some('*' | '+')) {
                            best = same.prefer(best);
                        }
                    }
                    best
                }
            };
            diagonal = same;
        }
        if !start || offset == 0 {
            longest[offset] = longest[offset].prefer(state[0]);
        }
    }
}

fn append(out: &mut String, piece: &str) -> Result<()> {
    if out.len() + piece.len() > MAX_BYTES {
        return Err(SqlError::new("54000", "replacement result too large"));
    }
    out.push_str(piece);
    Ok(())
}

fn substitute<const N: usize>(
    out: &mut String,
    text: &str,
    start: usize,
    hit: Hit<N>,
    mut to: &str,
) -> Result<()> {
    while let Some((prefix, tail)) = to.split_once('\\') {
        append(out, prefix)?;
        match tail.as_bytes().first() {
            Some(n @ b'1'..=b'9') => {
                let slot = 2 * usize::from(n - b'1');
                append(
                    out,
                    &text[hit.marks[slot] as usize..hit.marks[slot + 1] as usize],
                )?;
            }
            Some(b'&') => append(out, &text[start..hit.end as usize - 1])?,
            Some(b'\\') => append(out, "\\")?,
            _ => {
                append(out, "\\")?;
                to = tail;
                continue;
            }
        }
        to = &tail[1..];
    }
    append(out, to)
}

struct Options {
    start: usize,
    occurrence: usize,
    insensitive: bool,
}

fn replace<const N: usize>(
    text: &str,
    pattern: &str,
    to: &str,
    options: Options,
) -> Result<String> {
    let chars: Vec<_> = text.char_indices().collect();
    let mut longest = vec![Hit::<N>::empty(); text.len() + 1];
    let mut pattern = pattern.chars().peekable();
    let mut base = 0;
    let mut steps = 0;
    loop {
        let branch = parse_branch(&mut pattern, Some(base))?;
        steps += (branch.terms.len() + 1).saturating_mul(text.len() + 1);
        if steps > MAX_STEPS {
            return Err(limit());
        }
        let groups = branch.captures.len();
        endpoints(
            &chars,
            text.len(),
            branch,
            base,
            options.insensitive,
            &mut longest,
        );
        base += groups;
        if pattern.next_if_eq(&'|').is_none() {
            break;
        }
    }
    let mut out = String::new();
    let mut copied = 0;
    let mut consumed = 0;
    let mut occurrence = 0;
    let mut expansion = 0;
    for offset in chars
        .iter()
        .map(|c| c.0)
        .chain([text.len()])
        .skip(options.start)
    {
        let hit = longest[offset];
        if offset < consumed || hit.end == 0 {
            continue;
        }
        consumed = hit.end as usize - 1;
        occurrence += 1;
        if options.occurrence != 0 && options.occurrence != occurrence {
            continue;
        }
        // Even an unmatched capture can consume work without appending bytes.
        expansion += to.len();
        if expansion > MAX_BYTES {
            return Err(limit());
        }
        append(&mut out, &text[copied..offset])?;
        substitute(&mut out, text, offset, hit, to)?;
        copied = consumed;
        if options.occurrence != 0 {
            break;
        }
    }
    append(&mut out, &text[copied..])?;
    Ok(out)
}

pub(in crate::sql) fn regexp_replace(
    text: &str,
    pattern: &str,
    to: &str,
    flags: &str,
    start: i64,
    n: Option<i64>,
) -> Result<String> {
    if start <= 0 {
        return Err(SqlError::new(
            "22023",
            format!("invalid value for parameter \"start\": {start}"),
        ));
    }
    if let Some(count) = n {
        if count < 0 {
            return Err(SqlError::new(
                "22023",
                format!("invalid value for parameter \"n\": {count}"),
            ));
        }
    }
    let mut insensitive = false;
    let mut global = false;
    for (i, flag) in flags.chars().enumerate() {
        match flag {
            'g' => global = true,
            'i' => insensitive = true,
            'c' => insensitive = false,
            's' | 't' => (),
            'b' | 'e' | 'm' | 'n' | 'p' | 'q' | 'w' | 'x' => {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported regular expression option",
                ));
            }
            _ => {
                let error = SqlError::new(
                    "22023",
                    format!("invalid regular expression option: \"{flag}\""),
                );
                return Err(if i == 0 && flag.is_ascii_digit() && n.is_none() {
                    error.hint("If you meant to use regexp_replace() with a start parameter, cast the fourth argument to integer explicitly.")
                } else {
                    error
                });
            }
        }
    }
    if pattern.len() > MAX_PATTERN
        || text.len() > 256 * 1024
        || (pattern.len() + 1).saturating_mul(text.len() + 1) > MAX_STEPS
    {
        return Err(limit());
    }
    let options = Options {
        start: (start - 1) as usize,
        occurrence: n.unwrap_or(i64::from(!global)) as usize,
        insensitive,
    };
    if to
        .as_bytes()
        .windows(2)
        .any(|w| matches!(w, [b'\\', b'1'..=b'9']))
    {
        replace::<18>(text, pattern, to, options)
    } else {
        replace::<0>(text, pattern, to, options)
    }
}
