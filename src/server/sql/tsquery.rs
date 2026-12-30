use super::types::*;
use std::cmp::Ordering;

const MAX_BYTES: usize = 64 * 1024;
const MAX_TERMS: usize = 256;
const MAX_DISTANCE: u16 = 16384;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TsQuery(pub Vec<Term>, pub Vec<Node>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Word(usize),
    Not,
    And,
    Or,
    Phrase(u16),
}

impl Node {
    fn precedence(self) -> u8 {
        match self {
            Self::Word(_) => 5,
            Self::Not => 4,
            Self::Phrase(_) => 3,
            Self::And => 2,
            Self::Or => 1,
        }
    }
    fn code(self) -> u8 {
        match self {
            Self::Word(_) => 0,
            Self::Not => 1,
            Self::And => 2,
            Self::Or => 3,
            Self::Phrase(_) => 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub word: String,
    pub prefix: bool,
    pub weights: u8,
    // Distance from the previous operand. The first term and AND use None.
    pub distance: Option<u16>,
}

impl TryFrom<String> for TsQuery {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        let parsed = input(&value).map_err(|e| e.message)?;
        if parsed.render(true) != value {
            return Err("noncanonical stored tsquery".into());
        }
        Ok(parsed)
    }
}

impl From<TsQuery> for String {
    fn from(value: TsQuery) -> String {
        value.render(true)
    }
}

fn capacity() -> SqlError {
    SqlError::new("54001", "tsquery value limit exceeded")
}

fn distance_error() -> SqlError {
    SqlError::new(
        "22023",
        format!(
            "distance in phrase operator must be an integer value between zero and {MAX_DISTANCE} inclusive"
        ),
    )
}

pub fn input(original: &str) -> Result<TsQuery> {
    if original.len() > MAX_BYTES {
        return Err(capacity());
    }
    let syntax = || SqlError::new("42601", format!("syntax error in tsquery: \"{original}\""));
    if original.contains('\0') {
        return Err(syntax());
    }
    let mut terms = Vec::new();
    let mut chars = original.chars().peekable();
    let mut operators: Vec<Option<Node>> = Vec::new();
    let mut nodes = Vec::new();
    let mut need_word = true;
    loop {
        while chars.next_if(|c| c.is_ascii_whitespace()).is_some() {}
        if !need_word {
            let op = match chars.next() {
                None => break,
                Some(')') => {
                    while let Some(op) = operators.pop().ok_or_else(syntax)? {
                        nodes.push(op)
                    }
                    continue;
                }
                Some('&') => Node::And,
                Some('|') => Node::Or,
                Some('<') => {
                    let gap = if chars.next_if_eq(&'-').is_some() {
                        1
                    } else {
                        if !chars.peek().is_some_and(char::is_ascii_digit) {
                            return Err(syntax());
                        }
                        let mut gap = 0u32;
                        while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                            gap = gap * 10 + u32::from(digit as u8 - b'0');
                            if gap > u32::from(MAX_DISTANCE) {
                                return Err(distance_error());
                            }
                        }
                        gap as u16
                    };
                    chars.next_if_eq(&'>').ok_or_else(syntax)?;
                    Node::Phrase(gap)
                }
                _ => return Err(syntax()),
            };
            while let Some(Some(top)) = operators.last() {
                if top.precedence() < op.precedence() {
                    break;
                }
                nodes.push(operators.pop().unwrap().unwrap());
            }
            operators.push(Some(op));
            need_word = true;
            continue;
        }
        if operators.len() > 2 * MAX_TERMS {
            return Err(capacity());
        }
        match chars.peek() {
            None if operators.is_empty() && terms.is_empty() => break,
            None => {
                return Err(SqlError::new(
                    "42601",
                    format!("no operand in tsquery: \"{original}\""),
                ));
            }
            Some('!' | '(') => {
                operators.push((chars.next() == Some('!')).then_some(Node::Not));
                continue;
            }
            _ => {}
        }
        if terms.len() >= MAX_TERMS {
            return Err(capacity());
        }
        let quoted = chars.next_if_eq(&'\'').is_some();
        let mut word = String::new();
        loop {
            let Some(&c) = chars.peek() else {
                if quoted {
                    return Err(syntax());
                }
                break;
            };
            if !quoted
                && (c.is_ascii_whitespace() || matches!(c, '!' | '&' | '|' | '(' | ')' | '<' | ':'))
            {
                break;
            }
            chars.next();
            if c == '\\' {
                word.push(chars.next().ok_or_else(syntax)?);
            } else if quoted && c == '\'' && chars.next_if_eq(&'\'').is_none() {
                break;
            } else {
                word.push(c);
            }
        }
        if word.is_empty() {
            return Err(syntax());
        }
        if word.len() > 2047 {
            return Err(SqlError::new(
                "54000",
                format!("word is too long ({} bytes, max 2047 bytes)", word.len()),
            ));
        }
        let mut term = Term {
            word,
            prefix: false,
            weights: 0,
            distance: None,
        };
        if chars.next_if_eq(&':').is_some() {
            while let Some(c) = chars.next_if(|c| matches!(c, '*' | 'a'..='d' | 'A'..='D')) {
                if c == '*' {
                    term.prefix = true;
                } else {
                    term.weights |= 8 >> (c.to_ascii_uppercase() as u8 - b'A');
                }
            }
        }
        nodes.push(Node::Word(terms.len()));
        terms.push(term);
        need_word = false;
    }
    for op in operators.into_iter().rev() {
        nodes.push(op.ok_or_else(syntax)?);
    }
    finish(terms, nodes)
}

fn finish(terms: Vec<Term>, nodes: Vec<Node>) -> Result<TsQuery> {
    if nodes.len() > 2 * MAX_TERMS - 1 || terms.len() > MAX_TERMS {
        return Err(capacity());
    }
    let query = TsQuery(terms, nodes);
    if query.render(true).len() > MAX_BYTES {
        return Err(capacity());
    }
    Ok(query)
}

pub(super) fn checked(terms: Vec<Term>) -> Result<TsQuery> {
    if terms.len() > MAX_TERMS {
        return Err(capacity());
    }
    let mut nodes = Vec::new();
    for (i, term) in terms.iter().enumerate() {
        nodes.push(Node::Word(i));
        if i != 0 {
            nodes.push(term.distance.map_or(Node::And, Node::Phrase));
        }
        if term.distance.is_some_and(|d| d > MAX_DISTANCE) {
            return Err(distance_error());
        }
        if term.word.len() > 2047 {
            return Err(capacity());
        }
        if term.word.is_empty() || term.word.contains('\0') || term.weights > 15 {
            return Err(SqlError::new("XX000", "invalid tsquery operand"));
        }
    }
    let mut terms = terms;
    for term in &mut terms {
        term.distance = None;
    }
    finish(terms, nodes)
}

impl TsQuery {
    pub fn combine(mut self, other: Self, node: Node) -> Result<Self> {
        if self.0.is_empty() {
            return Ok(other);
        }
        if other.0.is_empty() {
            return Ok(self);
        }
        let offset = self.0.len();
        self.1.extend(other.1.into_iter().map(|n| {
            if let Node::Word(i) = n {
                Node::Word(i + offset)
            } else {
                n
            }
        }));
        self.0.extend(other.0);
        self.1.push(node);
        finish(self.0, self.1)
    }
    pub fn negate(mut self) -> Result<Self> {
        if !self.0.is_empty() {
            self.1.push(Node::Not);
        }
        finish(self.0, self.1)
    }
    pub fn output(&self) -> String {
        self.render(false)
    }

    // SQL flattens associative operators. Durable values retain grouping so
    // binary output and query ordering remain stable across a restart.
    fn render(&self, storage: bool) -> String {
        let mut stack: Vec<(String, u8)> = Vec::new();
        for &node in &self.1 {
            let prec = node.precedence();
            if let Node::Word(i) = node {
                let term = &self.0[i];
                let mut out = String::new();
                out.push('\'');
                out.push_str(&term.word.replace('\\', "\\\\").replace('\'', "''"));
                out.push('\'');
                if term.prefix || term.weights != 0 {
                    out.push(':');
                    if term.prefix {
                        out.push('*');
                    }
                    for (i, letter) in "ABCD".chars().enumerate() {
                        if term.weights & (8 >> i) != 0 {
                            out.push(letter);
                        }
                    }
                }
                stack.push((out, prec));
                continue;
            }
            let mut take = |right: bool| {
                let (text, p) = stack.pop().unwrap();
                if p < prec || right && p == prec && (storage || matches!(node, Node::Phrase(_))) {
                    format!("( {text} )")
                } else {
                    text
                }
            };
            let rhs = take(true);
            let text = match node {
                Node::Not => format!("!{rhs}"),
                Node::And => format!("{} & {rhs}", take(false)),
                Node::Or => format!("{} | {rhs}", take(false)),
                Node::Phrase(1) => format!("{} <-> {rhs}", take(false)),
                Node::Phrase(n) => format!("{} <{n}> {rhs}", take(false)),
                Node::Word(_) => unreachable!(),
            };
            stack.push((text, prec));
        }
        stack.pop().map(|p| p.0).unwrap_or_default()
    }

    pub fn valid(&self) -> bool {
        input(&self.render(true)).is_ok_and(|value| value.0 == self.0 && value.1 == self.1)
    }

    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.1.len() * size_of::<Node>()
            + self
                .0
                .iter()
                .map(|t| size_of::<Term>() + t.word.len())
                .sum::<usize>()
    }

    pub fn binary(&self) -> Vec<u8> {
        let mut out = (self.1.len() as u32).to_be_bytes().to_vec();
        for &node in self.1.iter().rev() {
            if let Node::Word(i) = node {
                let term = &self.0[i];
                out.extend([1, term.weights, term.prefix as u8]);
                out.extend(term.word.as_bytes());
                out.push(0);
            } else {
                out.extend([2, node.code()]);
                if let Node::Phrase(n) = node {
                    out.extend(n.to_be_bytes());
                }
            }
        }
        out
    }
}

pub fn from_binary(bytes: &[u8]) -> Result<TsQuery> {
    let invalid = || SqlError::new("22P03", "invalid binary tsquery");
    let (count, mut data) = bytes.split_first_chunk::<4>().ok_or_else(invalid)?;
    let count = u32::from_be_bytes(*count) as usize;
    if count > MAX_TERMS * 2 - 1 || bytes.len() > MAX_BYTES + MAX_TERMS * 6 {
        return Err(capacity());
    }
    let mut terms = Vec::new();
    let mut nodes = Vec::new();
    let mut pending = 1;
    for _ in 0..count {
        if pending == 0 {
            return Err(invalid());
        }
        if let Some(rest) = data.strip_prefix(&[2]) {
            let (&code, rest) = rest.split_first().ok_or_else(invalid)?;
            data = rest;
            if code != 1 {
                pending += 1;
            }
            nodes.push(match code {
                1 => Node::Not,
                2 => Node::And,
                3 => Node::Or,
                4 => {
                    let (n, rest) = data.split_first_chunk::<2>().ok_or_else(invalid)?;
                    data = rest;
                    let n = u16::from_be_bytes(*n);
                    if n > MAX_DISTANCE {
                        return Err(SqlError::new(
                            "XX000",
                            format!("invalid tsquery: invalid phrase distance {n}"),
                        ));
                    }
                    Node::Phrase(n)
                }
                _ => return Err(invalid()),
            });
            continue;
        }
        pending -= 1;
        nodes.push(Node::Word(terms.len()));
        let (&[1, weights, prefix], rest) = data.split_first_chunk::<3>().ok_or_else(invalid)?
        else {
            return Err(invalid());
        };
        let end = rest.iter().position(|b| *b == 0).ok_or_else(invalid)?;
        if weights > 15 || !(1..=2047).contains(&end) {
            return Err(SqlError::new("XX000", "invalid tsquery operand"));
        }
        let word = std::str::from_utf8(&rest[..end])
            .map_err(|_| SqlError::new("22021", "invalid tsquery encoding"))?;
        terms.push(Term {
            word: word.into(),
            weights,
            prefix: prefix != 0,
            distance: None,
        });
        data = &rest[end + 1..];
    }
    if !data.is_empty() || count > 0 && pending != 0 {
        return Err(invalid());
    }
    terms.reverse();
    nodes.reverse();
    for node in &mut nodes {
        if let Node::Word(i) = node {
            *i = terms.len() - 1 - *i;
        }
    }
    finish(terms, nodes)
}

// PostgreSQL's legacy operand sort key uses reflected CRC table entries
// with a left shift and compares the resulting value as a signed integer.
fn sort_key(word: &str) -> i32 {
    let mut crc = u32::MAX;
    for byte in word.bytes() {
        let mut entry = (crc >> 24) ^ u32::from(byte);
        for _ in 0..8 {
            entry = (entry >> 1) ^ if entry & 1 != 0 { 0xedb88320 } else { 0 };
        }
        crc = (crc << 8) ^ entry;
    }
    !crc as i32
}

impl Ord for TsQuery {
    fn cmp(&self, other: &Self) -> Ordering {
        let size = |q: &Self| q.0.iter().map(|t| t.word.len() + 1).sum::<usize>();
        self.1
            .len()
            .cmp(&other.1.len())
            .then_with(|| size(self).cmp(&size(other)))
            .then_with(|| {
                for (&a, &b) in self.1.iter().rev().zip(other.1.iter().rev()) {
                    let order = match (a, b) {
                        (Node::Word(i), Node::Word(j)) => {
                            let (x, y) = (&self.0[i].word, &other.0[j].word);
                            sort_key(y).cmp(&sort_key(x)).then_with(|| x.cmp(y))
                        }
                        _ => b.code().cmp(&a.code()),
                    };
                    if order != Ordering::Equal {
                        return order;
                    }
                }
                let distance = |n: &Node| {
                    if let Node::Phrase(d) = n {
                        Some(*d)
                    } else {
                        None
                    }
                };
                other
                    .1
                    .iter()
                    .filter_map(distance)
                    .cmp(self.1.iter().filter_map(distance))
            })
    }
}

impl PartialOrd for TsQuery {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for TsQuery {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for TsQuery {}
