use super::*;
use crate::sql::{
    bind::{Bound, Kind, coerce},
    float4::Float4,
    tsquery::{self, TsQuery},
};

pub(super) fn normalize(config: &str, text: &str) -> Result<TsQuery> {
    let query = tsquery::input(text)?;
    // A quoted group of words expands to a phrase, not a conjunction.
    if query.0.is_empty() {
        super::search::vector(config, "")?;
    }
    let mut terms = Vec::new();
    for mut term in query.0 {
        if !term.word.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err(SqlError::new(
                "0A000",
                "expected individual ASCII search words",
            ));
        }
        let mut vector = super::search::vector(config, &term.word)?;
        if let Some(entry) = vector.0.pop() {
            term.word = entry.word;
            terms.push(term);
        }
    }
    Ok(TsQuery(terms))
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
            let matched = !query.0.is_empty()
                && query.0.iter().all(|term| {
                    vector.0.iter().any(|entry| {
                        (if term.prefix {
                            entry.word.starts_with(&term.word)
                        } else {
                            entry.word == term.word
                        }) && (term.weights == 0
                            || entry.positions.is_empty()
                            || entry
                                .positions
                                .iter()
                                .any(|(_, weight)| term.weights & (1 << weight) != 0))
                    })
                });
            Ok(Value::Bool(matched))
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
    super::rank::rank(vector, query, *flags as i32).map(|v| Value::Float4(Float4::new(v)))
}
