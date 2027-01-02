use super::*;
use crate::sql::{
    array::{Array, Dimension, Element},
    bind::{Bound, Kind, coerce},
    float4::Float4,
    tsquery::Node,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    Nodes,
    Negate,
    Concat(Node),
    Strip,
    Delete,
    Filter,
    SetWeight,
    Words,
    Vector,
    Out,
    Rank,
    RankCd,
}

pub(in crate::sql) fn supported(name: &str, n: usize) -> bool {
    matches!(
        name,
        "numnode"
            | "tsquery_phrase"
            | "strip"
            | "ts_delete"
            | "ts_filter"
            | "tsvector_to_array"
            | "array_to_tsvector"
            | "tsvectorout"
            | "ts_rank"
            | "ts_rank_cd"
    ) || name == "setweight" && n == 3
}

pub(in crate::sql) fn bind(name: &str, args: Vec<Bound>, position: usize) -> Result<Bound> {
    use Type::*;
    let words = Array(Element::Text);
    let (function, ty, types) = match (name, args.len()) {
        ("numnode", 1) => (Function::Nodes, Int4, vec![TsQuery]),
        ("!!", 1) => (Function::Negate, TsQuery, vec![TsQuery]),
        ("&&" | "||" | "<->" | "tsquery_phrase", 2) => {
            let node = match name {
                "&&" => Node::And,
                "||" => Node::Or,
                _ => Node::Phrase(1),
            };
            (Function::Concat(node), TsQuery, vec![TsQuery, TsQuery])
        }
        ("tsquery_phrase", 3) => (
            Function::Concat(Node::Phrase(1)),
            TsQuery,
            vec![TsQuery, TsQuery, Int4],
        ),
        ("strip", 1) => (Function::Strip, TsVector, vec![TsVector]),
        ("ts_delete", 2) => (
            Function::Delete,
            TsVector,
            vec![TsVector, if args[1].ty == words { words } else { Text }],
        ),
        ("ts_filter", 2) => (
            Function::Filter,
            TsVector,
            vec![TsVector, Array(Element::Char)],
        ),
        ("setweight", 3) => (Function::SetWeight, TsVector, vec![TsVector, Char, words]),
        ("tsvector_to_array", 1) => (Function::Words, words, vec![TsVector]),
        ("array_to_tsvector", 1) => (Function::Vector, TsVector, vec![words]),
        ("tsvectorout", 1) => (Function::Out, Cstring, vec![TsVector]),
        ("ts_rank_cd" | "ts_rank", 2 | 3) => {
            let mut types = vec![TsVector, TsQuery];
            if args.len() == 3 {
                types.push(Int4);
            }
            (
                if name == "ts_rank" {
                    Function::Rank
                } else {
                    Function::RankCd
                },
                Float4,
                types,
            )
        }
        _ => return Err(SqlError::new("42883", "unsupported text search signature").at(position)),
    };
    let args = args
        .into_iter()
        .zip(types)
        .map(|(arg, target)| {
            if arg.ty != target && arg.ty != Unknown {
                return Err(SqlError::new("42883", "unexpected text search argument").at(position));
            }
            coerce(arg, target)
        })
        .collect::<Result<_>>()?;
    Ok(Bound {
        kind: Kind::Search(function, args),
        ty,
        label: if matches!(name, "&&" | "!!" | "||" | "<->") {
            "?column?"
        } else {
            name
        }
        .into(),
    })
}

pub(super) fn array(element: Element, values: Vec<Value>) -> Value {
    let dimensions = if values.is_empty() {
        Vec::new()
    } else {
        vec![Dimension {
            length: values.len(),
            lower: 1,
        }]
    };
    Value::Array(Box::new(Array {
        element,
        dimensions,
        values,
    }))
}

pub(in crate::sql) fn rows(v: TsVector) -> Vec<Vec<Value>> {
    v.0.into_iter()
        .map(|entry| {
            let mut row = vec![Value::Text(entry.word)];
            if entry.positions.is_empty() {
                row.extend([Value::Null, Value::Null]);
            } else {
                row.push(array(
                    Element::Int2,
                    entry
                        .positions
                        .iter()
                        .map(|p| Value::Integer(p.0.into()))
                        .collect(),
                ));
                row.push(array(
                    Element::Text,
                    entry
                        .positions
                        .iter()
                        .map(|p| Value::Text(char::from(b'D' - p.1).to_string()))
                        .collect(),
                ));
            }
            row
        })
        .collect()
}

fn weight(c: u8) -> Result<u8> {
    match c.to_ascii_uppercase() {
        code @ b'A'..=b'D' => Ok(b'D' - code),
        _ => Err(SqlError::new("22023", "unrecognized weight")),
    }
}

pub(in crate::sql) fn evaluate(function: Function, values: Vec<Value>) -> Result<Value> {
    if values.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let mut args = values.into_iter();
    match args.next().unwrap() {
        Value::TsQuery(q) => match function {
            Function::Nodes => Ok(Value::Integer(q.1.len() as i64)),
            Function::Negate => q.negate().map(Value::TsQuery),
            Function::Concat(mut op) => {
                let Some(Value::TsQuery(rhs)) = args.next() else {
                    unreachable!()
                };
                if let Some(Value::Integer(n)) = args.next() {
                    if !(0..=16384).contains(&n) {
                        return Err(SqlError::new(
                            "22023",
                            "distance in phrase operator must be an integer value between zero and 16384 inclusive",
                        ));
                    }
                    op = Node::Phrase(n as u16);
                }
                q.combine(rhs, op).map(Value::TsQuery)
            }
            _ => unreachable!(),
        },
        Value::Array(a) => {
            let mut words = std::collections::BTreeSet::new();
            for value in a.values {
                let Value::Text(word) = value else {
                    return Err(SqlError::new("22004", "lexeme array may not contain nulls"));
                };
                if word.is_empty() {
                    return Err(SqlError::new(
                        "22023",
                        "lexeme array may not contain empty strings",
                    ));
                }
                if word.len() > 2047 {
                    return Err(capacity());
                }
                words.insert(word);
            }
            search::checked(TsVector(
                words
                    .into_iter()
                    .map(|word| Lexeme {
                        word,
                        positions: Vec::new(),
                    })
                    .collect(),
            ))
            .map(Value::TsVector)
        }
        Value::TsVector(mut v) => {
            match function {
                Function::Out => return Ok(Value::Text(v.output())),
                Function::Words => {
                    return Ok(array(
                        Element::Text,
                        v.0.into_iter().map(|l| Value::Text(l.word)).collect(),
                    ));
                }
                Function::Strip => {
                    for l in &mut v.0 {
                        l.positions.clear();
                    }
                }
                Function::Delete | Function::SetWeight => {
                    let w = if matches!(function, Function::SetWeight) {
                        let Some(Value::Byte(c)) = args.next() else {
                            unreachable!()
                        };
                        Some(weight(c)?)
                    } else {
                        None
                    };
                    let words = match args.next().unwrap() {
                        Value::Array(a) => a.values,
                        val => vec![val],
                    }
                    .into_iter()
                    .filter_map(|v| {
                        if let Value::Text(w) = v {
                            Some(w)
                        } else {
                            None
                        }
                    })
                    .collect::<std::collections::BTreeSet<_>>();
                    v.0.retain_mut(|l| {
                        if !words.contains(&l.word) {
                            return true;
                        }
                        if let Some(w) = w {
                            for p in &mut l.positions {
                                p.1 = w;
                            }
                            true
                        } else {
                            false
                        }
                    });
                }
                Function::Filter => {
                    let Some(Value::Array(a)) = args.next() else {
                        unreachable!()
                    };
                    let mut mask = 0u8;
                    for val in a.values {
                        let Value::Byte(c) = val else {
                            return Err(SqlError::new(
                                "22004",
                                "weight array may not contain nulls",
                            ));
                        };
                        mask |= 1 << weight(c)?;
                    }
                    v.0.retain_mut(|l| {
                        l.positions.retain(|p| mask & (1 << p.1) != 0);
                        !l.positions.is_empty()
                    });
                }
                Function::Rank | Function::RankCd => {
                    let Some(Value::TsQuery(q)) = args.next() else {
                        unreachable!()
                    };
                    let flags = if let Some(Value::Integer(flags)) = args.next() {
                        flags as i32
                    } else {
                        0
                    };
                    let score = if matches!(function, Function::Rank) {
                        rank::frequency(&v, &q, flags)?
                    } else {
                        rank::rank(&v, &q, flags)?
                    };
                    return Ok(Value::Float4(Float4::new(score)));
                }
                _ => unreachable!(),
            }
            search::checked(v).map(Value::TsVector)
        }
        _ => Err(SqlError::new("XX000", "invalid text search arguments")),
    }
}
