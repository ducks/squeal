// The endpoint automaton cannot resolve variable-width backreferences.
// For these patterns retain distinct capture histories at each position.
use super::{
    Atom, Result, SqlError, bracket, repetition,
    replacement::{self, Hit, Mode},
};
use std::collections::HashSet;
use std::iter::Peekable;
use std::str::Chars;

const CAPTURES: usize = 12;
const STATES: usize = 65536;

fn invalid(message: &str) -> SqlError {
    SqlError::new("2201B", format!("invalid regular expression: {message}"))
}
fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported regular expression syntax")
}
fn limit() -> SqlError {
    SqlError::new("54000", "advanced regular expression work limit exceeded")
}

enum Node {
    Char(Atom),
    Assert(char),
    Ref(usize, bool),
    Group(Option<usize>, Expr),
    Look {
        behind: bool,
        positive: bool,
        expr: Expr,
    },
}

struct Part {
    node: Node,
    min: usize,
    max: usize,
    // A branch inherits the first preference, even if that quantifier
    // occurs inside a parenthesized expression.
    longest: Option<bool>,
    captures: std::ops::Range<usize>,
}

struct Expr {
    alternatives: Vec<Vec<Part>>,
    longest: Option<bool>,
}

impl Expr {
    fn nullable(&self) -> bool {
        self.alternatives.iter().any(|branch| {
            branch.iter().all(|part| {
                part.min == 0
                    || match &part.node {
                        Node::Char(_) => false,
                        Node::Group(_, expr) => expr.nullable(),
                        Node::Ref(_, nullable) => *nullable,
                        Node::Look { .. } | Node::Assert(_) => true,
                    }
            })
        })
    }
}

struct Parser<'a> {
    chars: Peekable<Chars<'a>>,
    groups: usize,
    closed: [Option<bool>; CAPTURES],
    has_refs: bool,
}

impl Parser<'_> {
    fn expression(&mut self, depth: usize, assertion: bool) -> Result<Expr> {
        if depth > 24 {
            return Err(limit());
        }
        let mut alternatives = vec![];
        loop {
            let mut branch = vec![];
            while let Some(ch) = self.chars.next_if(|c| !matches!(c, '|' | ')')) {
                let first = self.groups;
                let node = match ch {
                    '(' => {
                        let mut look = None;
                        let group = if self.chars.next_if_eq(&'?').is_some() {
                            let behind = self.chars.next_if_eq(&'<').is_some();
                            match self.chars.next() {
                                Some(':') if !behind => {}
                                Some(c @ ('=' | '!')) => look = Some((behind, c == '=')),
                                _ => return Err(unsupported()),
                            }
                            None
                        } else if !assertion {
                            if first >= CAPTURES {
                                return Err(limit());
                            }
                            self.groups += 1;
                            Some(first)
                        } else {
                            None
                        };
                        let expr = self.expression(depth + 1, assertion || look.is_some())?;
                        if self.chars.next_if_eq(&')').is_none() {
                            return Err(invalid("parentheses () not balanced"));
                        }
                        if let Some(n) = group {
                            self.closed[n] = Some(expr.nullable());
                        }
                        if let Some((behind, positive)) = look {
                            Node::Look {
                                behind,
                                positive,
                                expr,
                            }
                        } else {
                            Node::Group(group, expr)
                        }
                    }
                    '[' => Node::Char(bracket(&mut self.chars)?),
                    '.' => Node::Char(Atom::Dot),
                    '^' | '$' => Node::Assert(ch),
                    '\\' => self.escape(assertion)?,
                    '*' | '+' | '?' => return Err(invalid("quantifier operand invalid")),
                    '{' | '}' | ']' => return Err(unsupported()),
                    _ => Node::Char(Atom::Literal(ch)),
                };
                let mut longest = match &node {
                    Node::Group(_, expr) => expr.longest,
                    _ => None,
                };
                let mut min = 1;
                let mut max = 1;
                if let Some(q) = self.chars.next_if(|c| matches!(c, '*' | '+' | '?' | '{')) {
                    if matches!(node, Node::Assert(_) | Node::Look { .. }) {
                        return Err(invalid("quantifier operand invalid"));
                    }
                    let mut preference = true;
                    if q == '{' {
                        preference = self.chars.clone().find(|c| !c.is_ascii_digit()) == Some(',');
                        min = repetition(&mut self.chars)?;
                        max = min;
                    } else {
                        if q != '+' {
                            min = 0
                        }
                        if q != '?' {
                            max = usize::MAX
                        }
                    }
                    if preference {
                        longest = Some(self.chars.next_if_eq(&'?').is_none())
                    }
                }
                branch.push(Part {
                    node,
                    min,
                    max,
                    longest,
                    captures: first..self.groups,
                });
            }
            alternatives.push(branch);
            if self.chars.next_if_eq(&'|').is_none() {
                break;
            }
        }
        let longest = if alternatives.len() > 1 {
            Some(true)
        } else {
            alternatives[0].iter().find_map(|p| p.longest)
        };
        Ok(Expr {
            alternatives,
            longest,
        })
    }

    fn escape(&mut self, assertion: bool) -> Result<Node> {
        let bad = || invalid(r"invalid escape \ sequence");
        Ok(match self.chars.next().ok_or_else(bad)? {
            c @ '1'..='9' => {
                let n = c as usize - '1' as usize;
                if self.chars.peek().is_some_and(char::is_ascii_digit) {
                    return Err(unsupported());
                }
                let Some(nullable) = self.closed[n].filter(|_| !assertion) else {
                    return Err(invalid("invalid backreference number"));
                };
                self.has_refs = true;
                Node::Ref(n, nullable)
            }
            'x' => {
                let mut code = None;
                while let Some(d) = self.chars.next_if(char::is_ascii_hexdigit) {
                    code = Some(
                        code.unwrap_or(0u32).checked_mul(16).ok_or_else(bad)?
                            + d.to_digit(16).unwrap(),
                    );
                }
                Node::Char(Atom::Literal(
                    code.and_then(char::from_u32).ok_or_else(bad)?,
                ))
            }
            'w' => Node::Char(Atom::Word),
            's' => Node::Char(Atom::Space),
            'd' => Node::Char(Atom::Digit),
            c @ ('m' | 'M' | 'y' | 'Y' | 'A' | 'Z') => Node::Assert(c),
            c if !c.is_alphanumeric() => Node::Char(Atom::Literal(c)),
            _ => return Err(unsupported()),
        })
    }
}

// All positions are character indices until a complete match is selected.
// An absent capture must remain distinct from a participating empty capture.
#[derive(Hash, PartialEq, Eq, Clone, Copy, Default)]
struct State {
    pos: usize,
    groups: [Option<(usize, usize)>; CAPTURES],
    tentative: bool,
}

struct Run<'a> {
    chars: &'a [(usize, char)],
    mode: Mode,
    budget: usize,
    capture: bool,
}

fn rank(states: &mut [State], longest: Option<bool>) {
    if let Some(longest) = longest {
        states.sort_by_key(|s| if longest { usize::MAX - s.pos } else { s.pos });
    }
}

impl Run<'_> {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.budget = self.budget.checked_sub(n).ok_or_else(limit)?;
        Ok(())
    }

    fn expr(&mut self, expr: &Expr, start: State) -> Result<Vec<State>> {
        self.charge(1)?;
        let mut matches = vec![];
        for branch in &expr.alternatives {
            self.charge(1)?;
            let mut states = vec![start];
            for part in branch {
                let mut next = vec![];
                for state in states {
                    next.extend(self.repeat(part, state)?);
                }
                if next.is_empty() {
                    states = next;
                    break;
                }
                states = next;
            }
            matches.extend(states);
        }
        rank(&mut matches, expr.longest);
        Ok(matches)
    }

    fn repeat(&mut self, part: &Part, start: State) -> Result<Vec<State>> {
        self.charge(1)?;
        if part.min == 1 && part.max == 1 {
            let mut states = self.node(&part.node, start)?;
            rank(&mut states, part.longest);
            return Ok(states);
        }
        let mut results = vec![];
        let mut frontier = vec![start];
        let mut seen = HashSet::new();
        for count in 0..=part.max {
            if count >= part.min {
                results.extend_from_slice(&frontier);
                if count == part.max {
                    break;
                }
            }
            let mut next = vec![];
            // Before the minimum is met each repetition is required.
            // Afterwards a revisited state has identical continuations.
            if count < part.min {
                seen.clear()
            }
            for mut state in frontier {
                state.groups[part.captures.clone()].fill(None);
                for s in self.node(&part.node, state)? {
                    if seen.insert(s) {
                        next.push(s)
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            frontier = next;
        }
        rank(&mut results, part.longest);
        Ok(results)
    }

    fn node(&mut self, node: &Node, mut state: State) -> Result<Vec<State>> {
        self.charge(1)?;
        let pos = state.pos;
        let ok = match node {
            Node::Char(atom) => {
                state.pos += 1;
                replacement::accepts(atom, self.chars, pos, self.mode)
            }
            Node::Ref(group, nullable) => {
                let Some((a, b)) = state.groups[*group] else {
                    // The search automaton can propose a zero-width match for
                    // a nullable group. Dissection rejects an absent capture.
                    state.tentative = true;
                    return Ok(if *nullable { vec![state] } else { vec![] });
                };
                self.charge(b - a)?;
                state.pos += b - a;
                state.pos <= self.chars.len()
                    && self.chars[a..b]
                        .iter()
                        .zip(&self.chars[pos..state.pos])
                        .all(|((_, a), (_, b))| {
                            a == b || self.mode.insensitive && a.eq_ignore_ascii_case(b)
                        })
            }
            Node::Assert(test) => {
                let before = pos.checked_sub(1).map(|i| self.chars[i].1);
                let after = self.chars.get(pos).map(|c| c.1);
                let word = |c| Atom::Word.accepts(c);
                let left = before.is_some_and(word);
                let right = after.is_some_and(word);
                match test {
                    '^' => before.is_none() || self.mode.nl_anchor && before == Some('\n'),
                    '$' => after.is_none() || self.mode.nl_anchor && after == Some('\n'),
                    'A' => before.is_none(),
                    'Z' => after.is_none(),
                    'm' => !left && right,
                    'M' => left && !right,
                    'y' => left != right,
                    'Y' => left == right,
                    _ => unreachable!(),
                }
            }
            Node::Look {
                behind,
                positive,
                expr,
            } => {
                let mut found = false;
                for from in (if *behind { 0 } else { pos }..=pos).rev() {
                    if self
                        .expr(expr, State { pos: from, ..state })?
                        .iter()
                        .any(|s| !*behind || s.pos == pos)
                    {
                        found = true;
                        break;
                    }
                }
                found == *positive
            }
            Node::Group(group, expr) => {
                let mut hits = self.expr(expr, state)?;
                if let Some(n) = group.filter(|_| self.capture) {
                    for hit in &mut hits {
                        hit.groups[n] = Some((pos, hit.pos));
                    }
                }
                return Ok(hits);
            }
        };
        Ok(if ok { vec![state] } else { vec![] })
    }
}

pub(super) fn scan<const N: usize>(
    pattern: &str,
    chars: &[(usize, char)],
    mode: Mode,
    start: usize,
    hits: &mut [Hit<N>],
    first: bool,
) -> Result<usize> {
    let mut parser = Parser {
        chars: pattern.chars().peekable(),
        groups: 0,
        closed: [None; CAPTURES],
        has_refs: false,
    };
    let expr = parser.expression(0, false)?;
    if parser.chars.next().is_some() {
        return Err(invalid("parentheses () not balanced"));
    }
    let mut run = Run {
        chars,
        mode,
        budget: STATES,
        capture: N > 0 || parser.has_refs,
    };
    let len = hits.len() - 1;
    let offset = |i: usize| chars.get(i).map_or(len, |c| c.0);
    let mut pos = start;
    while pos <= chars.len() {
        let state = State {
            pos,
            ..Default::default()
        };
        let candidates = run.expr(&expr, state)?;
        if let Some(found) = candidates.iter().find(|s| !s.tentative) {
            let mut hit = Hit::empty();
            hit.end = offset(found.pos) as u32 + 1;
            for (i, group) in found
                .groups
                .iter()
                .skip(mode.first_group)
                .take(N / 2)
                .enumerate()
            {
                if let Some((a, b)) = group {
                    hit.marks[i * 2] = offset(*a) as u32;
                    hit.marks[i * 2 + 1] = offset(*b) as u32;
                }
            }
            hits[offset(pos)] = hit;
            if first {
                break;
            }
            pos = found.pos.max(pos + 1);
        } else {
            let rejected_empty = candidates.iter().any(|s| s.pos == pos);
            pos += 1;
            // PostgreSQL cfindloop restarts strictly before the end of
            // input after rejecting the candidate window (close++).
            if rejected_empty && pos == chars.len() {
                break;
            }
        }
    }
    Ok(parser.groups)
}

// Extract only the obligatory literal run at the beginning of a single
// anchored branch. A partial run can narrow a scan but never replaces the
// predicate. Even a single ambiguous transition ends extraction.
pub(in crate::sql) fn prefix(pattern: &str) -> Option<(String, bool)> {
    if pattern.len() > super::MAX_PATTERN {
        return None;
    }
    let mut parser = Parser {
        chars: pattern.chars().peekable(),
        groups: 0,
        closed: [None; CAPTURES],
        has_refs: false,
    };
    let expr = parser.expression(0, false).ok()?;
    if parser.chars.peek().is_some() {
        return None;
    }
    let [branch] = expr.alternatives.as_slice() else {
        return None;
    };
    let (anchor, parts) = branch.split_first()?;
    if !matches!(anchor.node, Node::Assert('^' | 'A')) {
        return None;
    }
    let mut literal = String::new();
    for part in parts {
        if matches!(part.node, Node::Assert('$' | 'Z')) {
            return Some((literal, true));
        }
        if !append_literal(part, &mut literal) {
            break;
        }
    }
    (!literal.is_empty()).then_some((literal, false))
}

fn append_literal(part: &Part, literal: &mut String) -> bool {
    if part.min == 0 {
        return false;
    }
    match &part.node {
        Node::Char(Atom::Literal(c)) => literal.push(*c),
        Node::Group(_, expr) => {
            let [branch] = expr.alternatives.as_slice() else {
                return false;
            };
            if !branch.iter().all(|p| append_literal(p, literal)) {
                return false;
            }
        }
        _ => return false,
    }
    part.max == 1
}
