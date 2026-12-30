use super::*;
use crate::sql::{
    bind::{Bound, Kind, coerce},
    tsquery::{self, Node, Term, TsQuery},
};

pub(super) fn normalize(config: &str, text: &str) -> Result<TsQuery> {
    let mut query = tsquery::input(text)?;
    for (i, node) in query.1.iter().enumerate().skip(1) {
        match node {
            Node::Word(n) if i % 2 == 1 && *n == i.div_ceil(2) => {}
            Node::And if i % 2 == 0 => {}
            Node::Phrase(gap) if i % 2 == 0 => query.0[i / 2].distance = Some(*gap),
            _ => {
                return Err(SqlError::new(
                    "0A000",
                    "structured to_tsquery normalization is unsupported",
                ));
            }
        }
    }
    if query
        .0
        .iter()
        .skip(1)
        .any(|t| t.distance.is_some() != query.0[1].distance.is_some())
    {
        return Err(SqlError::new(
            "0A000",
            "mixed to_tsquery normalization is unsupported",
        ));
    }
    let english = super::search::is_english(config)?;
    let conjunction = query.0.get(1).is_some_and(|term| term.distance.is_none());
    let mut terms = Vec::new();
    let mut gap = 0u16;
    for term in query.0 {
        // A quoted group expands to a phrase. Count the original positions,
        // including stop words, before dropping unindexed tokens.
        for (i, word) in super::search::tokens(english, &term.word)?.enumerate() {
            if conjunction && i > 0 {
                return Err(SqlError::new(
                    "0A000",
                    "multiword operands inside conjunctions are unsupported",
                ));
            }
            let distance = if i == 0 { term.distance } else { Some(1) };
            gap = gap
                .checked_add(distance.unwrap_or(0))
                .ok_or_else(|| SqlError::new("54001", "phrase distance limit exceeded"))?;
            let Some(word) = word? else {
                continue;
            };
            let distance = (!terms.is_empty() && distance.is_some()).then_some(gap);
            terms.push(Term {
                word,
                distance,
                ..term
            });
            gap = 0;
        }
    }
    tsquery::checked(terms)
}

// Positions are phrase end points. A negative operand represents the
// complement of its finite exclusions, even beyond the last document word.
#[derive(Default)]
struct Match {
    present: bool,
    ends: std::collections::BTreeSet<u32>,
    inverted: bool,
    width: u32,
    stripped: bool,
}

impl Match {
    fn combine(self, other: Self, node: Node) -> Self {
        // A failed alternative has no span to align. For example an
        // absent two-word phrase must not shift a matching single word.
        if node == Node::Or {
            let present = self.present || other.present;
            if !self.inverted && self.ends.is_empty() && !self.stripped {
                return Self { present, ..other };
            }
            if !other.inverted && other.ends.is_empty() && !other.stripped {
                return Self { present, ..self };
            }
        }
        let (width, left, right) = if let Node::Phrase(gap) = node {
            let delta = u32::from(gap) + other.width;
            (self.width + delta, delta, 0)
        } else {
            let width = self.width.max(other.width);
            (width, width - self.width, width - other.width)
        };
        let combine = |a, b| if node == Node::Or { a || b } else { a && b };
        let inverted = combine(self.inverted, other.inverted);
        let a = self
            .ends
            .into_iter()
            .map(|n| n + left)
            .collect::<std::collections::BTreeSet<_>>();
        let b = other
            .ends
            .into_iter()
            .map(|n| n + right)
            .collect::<std::collections::BTreeSet<_>>();
        let ends = a
            .union(&b)
            .copied()
            .filter(|n| {
                combine(
                    a.contains(n) ^ self.inverted,
                    b.contains(n) ^ other.inverted,
                ) != inverted
            })
            .collect::<std::collections::BTreeSet<_>>();
        let stripped = self.stripped || other.stripped;
        let present = if matches!(node, Node::Phrase(_)) {
            !stripped && (inverted || !ends.is_empty())
        } else {
            combine(self.present, other.present)
        };
        Self {
            present,
            ends,
            inverted,
            width,
            stripped,
        }
    }
}

pub(super) fn matches(vector: &TsVector, query: &TsQuery) -> bool {
    let mut stack: Vec<Match> = Vec::new();
    for &node in &query.1 {
        match node {
            Node::Word(i) => {
                let term = &query.0[i];
                let mut m = Match::default();
                for entry in &vector.0 {
                    if entry.word != term.word
                        && !(term.prefix && entry.word.starts_with(&term.word))
                    {
                        continue;
                    }
                    m.stripped |= entry.positions.is_empty();
                    for &(pos, weight) in &entry.positions {
                        if term.weights == 0 || term.weights & (1 << weight) != 0 {
                            m.ends.insert(u32::from(pos));
                        }
                    }
                }
                m.present = m.stripped || !m.ends.is_empty();
                stack.push(m);
            }
            Node::Not => {
                let m = stack.last_mut().unwrap();
                m.present = !m.present;
                m.inverted = !m.inverted;
            }
            _ => {
                let rhs = stack.pop().unwrap();
                let lhs = stack.pop().unwrap();
                stack.push(lhs.combine(rhs, node));
            }
        }
    }
    stack.pop().is_some_and(|m| m.present)
}

pub(in crate::sql) fn binary(op: &str, a: Bound, b: Bound, position: usize) -> Result<Bound> {
    use Type::*;
    let (left, right, ty) = match (op, a.ty, b.ty) {
        ("|", Int4, Int4 | Unknown) | ("|", Unknown, Int4) => (Int4, Int4, Int4),
        ("@@", TsVector, TsQuery | Unknown) | ("@@", Unknown, TsQuery) => (TsVector, TsQuery, Bool),
        ("@@", TsQuery, TsVector | Unknown) | ("@@", Unknown, TsVector) => {
            (TsQuery, TsVector, Bool)
        }
        (_, Unknown, Unknown) => {
            return Err(SqlError::new("42725", "ambiguous operator").at(position));
        }
        _ => {
            return Err(
                SqlError::new("0A000", "unsupported search or bitwise operands").at(position),
            );
        }
    };
    Ok(Bound {
        kind: Kind::Binary(
            op.into(),
            Box::new(coerce(a, left)?),
            Box::new(coerce(b, right)?),
        ),
        ty,
        label: "?column?".into(),
    })
}

pub(in crate::sql) fn evaluate(op: &str, left: Value, right: Value) -> Result<Value> {
    match (op, left, right) {
        (_, Value::Null, _) | (_, _, Value::Null) => Ok(Value::Null),
        ("|", Value::Integer(a), Value::Integer(b)) => Ok(Value::Integer(a | b)),
        ("@@", Value::TsVector(vector), Value::TsQuery(query))
        | ("@@", Value::TsQuery(query), Value::TsVector(vector)) => {
            Ok(Value::Bool(matches(&vector, &query)))
        }
        _ => Err(SqlError::new("XX000", "invalid search or bitwise operands")),
    }
}
