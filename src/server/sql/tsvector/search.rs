use super::*;
use crate::sql::{
    bind::{Bound, Kind, coerce},
    functions::Function,
};
use rust_stemmers::{Algorithm, Stemmer};
use std::collections::BTreeSet;
use std::sync::LazyLock;

static ENGLISH_STOPS: LazyLock<BTreeSet<&str>> =
    LazyLock::new(|| include_str!("english.stop").lines().collect());
static ENGLISH: LazyLock<Stemmer> = LazyLock::new(|| Stemmer::create(Algorithm::English));

pub(in crate::sql) fn bind(
    function: Function,
    left: Bound,
    right: Bound,
    position: usize,
) -> Result<Bound> {
    let name = crate::sql::functions::name_for_oid(function as u32).unwrap();
    let (a, b) = match function {
        Function::TsLexize
        | Function::ToTsVector
        | Function::ToTsQuery
        | Function::PhraseToTsQuery => {
            if matches!(left.kind, Kind::Parameter(..) | Kind::InferredParameter(..)) {
                return Err(SqlError::new(
                    "0A000",
                    format!("{name} requires a literal configuration"),
                )
                .at(position));
            }
            if left.ty != Type::Unknown
                || !matches!(
                    right.ty.string_cast_type(),
                    Type::Unknown | Type::Text | Type::Name
                )
            {
                return Err(
                    SqlError::new("42883", format!("expected {name}(regconfig, text)"))
                        .at(position),
                );
            }
            (Type::Text, Type::Text)
        }
        Function::SetWeight => {
            if !matches!(left.ty, Type::Unknown | Type::TsVector)
                || !matches!(right.ty, Type::Unknown | Type::Char)
            {
                return Err(
                    SqlError::new("42883", "expected setweight(tsvector, \"char\")").at(position),
                );
            }
            (Type::TsVector, Type::Char)
        }
        _ => unreachable!(),
    };
    Ok(Bound {
        kind: Kind::TextSearch(
            function,
            Box::new(coerce(left, a)?),
            Box::new(coerce(right, b)?),
        ),
        ty: if function == Function::TsLexize {
            Type::Array(crate::sql::array::Element::Text)
        } else if matches!(function, Function::ToTsQuery | Function::PhraseToTsQuery) {
            Type::TsQuery
        } else {
            Type::TsVector
        },
        label: name.into(),
    })
}

pub(in crate::sql) fn evaluate(
    context: crate::sql::EvaluationContext,
    function: Function,
    left: Value,
    right: Value,
) -> Result<Value> {
    if function == Function::TsLexize {
        let (Value::Text(name), Value::Text(word)) = (left, right) else {
            return Ok(Value::Null);
        };
        if word.len() > MAX_INPUT {
            return Err(capacity());
        }
        let resolver = context
            .resolver
            .ok_or_else(|| SqlError::new("0A000", "dictionary lookup requires a catalog"))?;
        return Ok(match resolver.lexize(&name, &word, context.search_path)? {
            Some(words) => super::edit::array(
                crate::sql::array::Element::Text,
                words.into_iter().map(Value::Text).collect(),
            ),
            None => Value::Null,
        });
    }
    if let (Function::ToTsVector, Value::Text(config), Value::Text(text), Some(resolver)) =
        (function, &left, &right, context.resolver)
        && let Some(map) = resolver.mappings(config, context.search_path)
    {
        let positions = map_tokens(text, |ids, words| resolver.recognize(ids, words), map)?;
        let mut entries = BTreeMap::<String, Vec<(u16, u8)>>::new();
        for (i, position) in positions.into_iter().enumerate() {
            let pos = (i + 1).min(16383) as u16;
            for word in position.forms.into_iter().flatten() {
                let refs = entries.entry(word).or_default();
                if refs.len() < MAX_POSITIONS - 1 && refs.last() != Some(&(pos, 0)) {
                    refs.push((pos, 0));
                }
                if entries.len() > MAX_LEXEMES {
                    return Err(capacity());
                }
            }
        }
        return finish(entries).map(Value::TsVector);
    }
    if let (
        Function::ToTsQuery | Function::PhraseToTsQuery,
        Value::Text(config),
        Value::Text(text),
        Some(resolver),
    ) = (function, &left, &right, context.resolver)
        && let Some(map) = resolver.mappings(config, context.search_path)
    {
        let scan = |word: &str| map_tokens(word, |ids, words| resolver.recognize(ids, words), map);
        return super::matching::mapped(text, function == Function::PhraseToTsQuery, scan)
            .map(Value::TsQuery);
    }
    let left = match (left, context.resolver) {
        (Value::Text(config), Some(resolver)) => {
            Value::Text(resolver.configuration(config, context.search_path))
        }
        (v, _) => v,
    };
    match (function, left, right) {
        (_, Value::Null, _) | (_, _, Value::Null) => Ok(Value::Null),
        (
            Function::ToTsQuery | Function::PhraseToTsQuery,
            Value::Text(config),
            Value::Text(text),
        ) => super::matching::normalize(&config, &text, function == Function::PhraseToTsQuery)
            .map(Value::TsQuery),
        (Function::ToTsVector, Value::Text(config), Value::Text(text)) => {
            vector(&config, &text).map(Value::TsVector)
        }
        (Function::SetWeight, Value::TsVector(mut vector), Value::Byte(weight)) => {
            let weight = match weight.to_ascii_uppercase() {
                code @ b'A'..=b'D' => b'D' - code,
                _ => return Err(SqlError::new("22023", "unrecognized weight")),
            };
            for entry in &mut vector.0 {
                for position in &mut entry.positions {
                    position.1 = weight;
                }
            }
            checked(vector).map(Value::TsVector)
        }
        _ => Err(SqlError::new("XX000", "invalid text search operands")),
    }
}

pub(super) fn checked(vector: TsVector) -> Result<TsVector> {
    if vector.0.len() > MAX_LEXEMES || vector.output().len() > MAX_INPUT {
        return Err(capacity());
    }
    Ok(vector)
}

pub(super) fn is_english(config: &str) -> Result<bool> {
    match config.to_ascii_lowercase().as_str() {
        "english" | "pg_catalog.english" => Ok(true),
        "simple" | "pg_catalog.simple" => Ok(false),
        _ => Err(SqlError::new(
            "0A000",
            "unsupported text search configuration",
        )),
    }
}

pub(super) fn tokens(
    english: bool,
    text: &str,
) -> Result<impl Iterator<Item = Result<Option<String>>> + '_> {
    if text.len() > MAX_INPUT {
        return Err(capacity());
    }
    Ok(super::words::scan(text)?
        .into_iter()
        .map(move |(token, class)| {
            if token.len() > 2047 {
                return Err(capacity());
            }
            let mut word = token.to_ascii_lowercase();
            if english && matches!(class, 1 | 2 | 10 | 11 | 16 | 17) {
                if ENGLISH_STOPS.contains(word.as_str()) {
                    return Ok(None);
                }
                word = ENGLISH.stem(&word).into_owned();
            }
            Ok(Some(word))
        }))
}

fn vector(config: &str, text: &str) -> Result<TsVector> {
    let mut entries = BTreeMap::<String, Vec<(u16, u8)>>::new();
    for (index, word) in tokens(is_english(config)?, text)?.enumerate() {
        let Some(word) = word? else {
            continue;
        };
        // Stop words leave gaps. to_tsany.c keeps one fewer position than
        // the tsvector input and concatenation paths.
        let pos = (index + 1).min(16383) as u16;
        let positions = entries.entry(word).or_default();
        if positions.len() < MAX_POSITIONS - 1 && positions.last() != Some(&(pos, 0)) {
            positions.push((pos, 0));
        }
        if entries.len() > MAX_LEXEMES {
            return Err(capacity());
        }
    }
    finish(entries)
}

fn finish(entries: BTreeMap<String, Vec<(u16, u8)>>) -> Result<TsVector> {
    checked(TsVector(
        entries
            .into_iter()
            .map(|(word, positions)| Lexeme { word, positions })
            .collect(),
    ))
}

pub(in crate::sql) fn concat(left: Value, right: Value) -> Result<Value> {
    let (left, right) = match (left, right) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (Value::TsVector(left), Value::TsVector(right)) => (left, right),
        _ => {
            return Err(SqlError::new(
                "XX000",
                "invalid tsvector concatenation operands",
            ));
        }
    };
    let offset = left
        .0
        .iter()
        .filter_map(|entry| entry.positions.last().map(|p| p.0))
        .max()
        .unwrap_or(0);
    let mut entries: BTreeMap<_, _> = left
        .0
        .into_iter()
        .map(|entry| (entry.word, entry.positions))
        .collect();
    for entry in right.0 {
        let positions = entries.entry(entry.word).or_default();
        for (pos, weight) in entry.positions {
            if positions.len() == MAX_POSITIONS || positions.last().is_some_and(|p| p.0 == 16383) {
                break;
            }
            positions.push(((pos + offset).min(16383), weight));
        }
    }
    finish(entries).map(Value::TsVector)
}

pub(in crate::sql) fn simple_lexemes(word: &str, stop: bool, stem: bool) -> Vec<String> {
    let text = word.to_ascii_lowercase();
    if text.is_empty() || stop && ENGLISH_STOPS.contains(text.as_str()) {
        return vec![];
    }
    vec![if stem {
        ENGLISH.stem(&text).into_owned()
    } else {
        text
    }]
}

#[derive(Default)]
pub(in crate::sql) struct Position {
    pub forms: Vec<Vec<String>>,
    pub prefix: bool,
}
impl Position {
    pub(in crate::sql) fn single(words: Vec<String>) -> Self {
        Self {
            prefix: false,
            forms: words.into_iter().map(|w| vec![w]).collect(),
        }
    }
}

fn map_tokens(
    text: &str,
    recognize: impl Fn(&[i64], &[&str]) -> Result<(usize, Vec<Position>)>,
    map: &BTreeMap<i64, Vec<i64>>,
) -> Result<Vec<Position>> {
    if text.len() > MAX_INPUT {
        return Err(capacity());
    }
    let tokens = super::words::scan(text)?;
    if tokens.iter().any(|(w, _)| w.len() > 2047) {
        return Err(capacity());
    }
    let words = tokens.iter().map(|(w, _)| *w).collect::<Vec<_>>();
    let mut positions = Vec::new();
    let mut i = 0;
    let mut count = 0;
    while i < words.len() {
        let Some(ids) = map.get(&tokens[i].1) else {
            i += 1;
            continue;
        };
        let (used, output) = recognize(ids, &words[i..])?;
        count += output
            .iter()
            .flat_map(|p| p.forms.iter().flatten())
            .map(|word| word.len() + 1)
            .sum::<usize>();
        if count > MAX_INPUT * 8 {
            return Err(capacity());
        }
        positions.extend(output);
        i += used;
    }
    Ok(positions)
}
