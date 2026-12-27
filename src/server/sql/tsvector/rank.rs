use super::TsVector;
use crate::sql::{
    tsquery::TsQuery,
    types::{Result, SqlError},
};

const WEIGHTS: [f32; 4] = [0.1, 0.2, 0.4, 1.0];

pub(in crate::sql) fn rank(vector: &TsVector, query: &TsQuery, normalization: i32) -> Result<f32> {
    let term = match query.0.as_slice() {
        [] => return Ok(0.0),
        [term] => term,
        _ => {
            return Err(SqlError::new(
                "0A000",
                "ts_rank_cd requires a single query operand",
            ));
        }
    };

    // Each positioned hit is a complete one-word cover. Stripped lexemes
    // contribute to document length but never produce covers.
    let mut length = 0;
    let mut hits = Vec::new();
    for entry in &vector.0 {
        length += entry.positions.len().max(1);
        if entry.word == term.word || (term.prefix && entry.word.starts_with(&term.word)) {
            for &(position, weight) in &entry.positions {
                if term.weights == 0 || term.weights & (1 << weight) != 0 {
                    hits.push((position, weight));
                }
            }
        }
    }
    if hits.is_empty() {
        return Ok(0.0);
    }

    let mut score: f64 = hits
        .iter()
        .map(|&(_, w)| f64::from(WEIGHTS[w as usize]))
        .sum();
    let unique = vector.0.len() as f64;
    if normalization & 1 != 0 {
        score /= (length as f64 + 1.0).ln();
    }
    if normalization & 2 != 0 {
        score /= length as f64;
    }
    if normalization & 4 != 0 {
        hits.sort_unstable();
        let mut distance = 0.0;
        for pair in hits.windows(2) {
            let gap = pair[1].0 - pair[0].0;
            if gap != 0 {
                distance += 1.0 / f64::from(gap);
            }
        }
        if distance > 0.0 {
            score /= hits.len() as f64 / distance;
        }
    }
    if normalization & 8 != 0 {
        score /= unique;
    }
    if normalization & 16 != 0 {
        score /= (unique + 1.0).ln() / std::f64::consts::LN_2;
    }
    if normalization & 32 != 0 {
        score /= score + 1.0;
    }
    Ok(score as f32)
}
