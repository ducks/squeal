use super::*;
use crate::sql::{
    bind::{Bound, Kind, coerce},
    float4::Float4,
    tsquery::{self, Term, TsQuery},
};

pub(super) fn normalize(config: &str, text: &str) -> Result<TsQuery> {
    let query = tsquery::input(text)?;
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

fn matches(vector: &TsVector, query: &TsQuery) -> bool {
    let phrase = query.0.iter().any(|term| term.distance.is_some());
    let mut ends = std::collections::BTreeSet::new();
    for term in &query.0 {
        let mut entries = vector.0.iter().filter(|entry| {
            entry.word == term.word || (term.prefix && entry.word.starts_with(&term.word))
        });
        let accepts = |weight: u8| term.weights == 0 || term.weights & (1 << weight) != 0;
        if !phrase {
            if !entries.any(|entry| {
                entry.positions.is_empty()
                    || entry.positions.iter().any(|&(_, weight)| accepts(weight))
            }) {
                return false;
            }
            continue;
        }
        // Retain each possible end of the phrase so far. Stripped entries
        // have no positional evidence, even when the word itself matches.
        let mut next = std::collections::BTreeSet::new();
        for entry in entries {
            for &(position, weight) in &entry.positions {
                if accepts(weight)
                    && term.distance.is_none_or(|gap| {
                        position
                            .checked_sub(gap)
                            .is_some_and(|prev| ends.contains(&prev))
                    })
                {
                    next.insert(position);
                }
            }
        }
        if next.is_empty() {
            return false;
        }
        ends = next;
    }
    !query.0.is_empty()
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

pub(in crate::sql) fn bind_rank(args: Vec<Bound>, position: usize) -> Result<Bound> {
    if args.len() != 3 {
        return Err(
            SqlError::new("0A000", "expected ts_rank_cd(vector, query, normalization)")
                .at(position),
        );
    }
    let args = args
        .into_iter()
        .zip([Type::TsVector, Type::TsQuery, Type::Int4])
        .map(|(arg, target)| {
            if arg.ty != target && arg.ty != Type::Unknown {
                return Err(SqlError::new("42883", "unexpected ts_rank_cd argument").at(position));
            }
            coerce(arg, target)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Bound {
        kind: Kind::Rank(args),
        ty: Type::Float4,
        label: "ts_rank_cd".into(),
    })
}

pub(in crate::sql) fn rank_value(values: &[Value]) -> Result<Value> {
    if values.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let [
        Value::TsVector(vector),
        Value::TsQuery(query),
        Value::Integer(flags),
    ] = values
    else {
        return Err(SqlError::new("XX000", "invalid ts_rank_cd arguments"));
    };
    if query.0.iter().any(|t| t.distance.is_some()) {
        return Err(SqlError::new("0A000", "phrase ranking is unsupported"));
    }
    super::rank::rank(vector, query, *flags as i32).map(|v| Value::Float4(Float4::new(v)))
}
