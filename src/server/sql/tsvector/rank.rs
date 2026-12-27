use super::TsVector;
use crate::sql::{tsquery::TsQuery, types::Result};

const WEIGHTS: [f32; 4] = [0.1, 0.2, 0.4, 1.0];

// PostgreSQL breaks position ties by weight and then lexeme order.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Hit {
    position: u16,
    weight: u8,
    entry: usize,
}

fn cover_score(cover: &[Hit]) -> f64 {
    let last = cover.len() - 1;
    let span = usize::from(cover[last].position - cover[0].position);
    // Positions can coincide, including at the tsvector position limit.
    let noise = span.checked_sub(last).unwrap_or(last / 2);
    let inverse_sum: f64 = cover
        .iter()
        .map(|hit| 1.0 / f64::from(WEIGHTS[hit.weight as usize]))
        .sum();
    cover.len() as f64 / inverse_sum / (1 + noise) as f64
}

pub(in crate::sql) fn rank(vector: &TsVector, query: &TsQuery, normalization: i32) -> Result<f32> {
    if query.0.is_empty() {
        return Ok(0.0);
    }
    let accepts = |index: usize, weight: u8| {
        let mask = query.0[index].weights;
        mask == 0 || mask & (1 << weight) != 0
    };
    let mut length = 0;
    let mut hits = Vec::new();
    let mut operands = Vec::with_capacity(vector.0.len());
    for (entry, lexeme) in vector.0.iter().enumerate() {
        // Stripped words contribute to length but cannot form covers.
        length += lexeme.positions.len().max(1);
        let terms: Vec<_> = query
            .0
            .iter()
            .enumerate()
            .filter_map(|(i, term)| {
                (lexeme.word == term.word || (term.prefix && lexeme.word.starts_with(&term.word)))
                    .then_some(i)
            })
            .collect();
        for &(position, weight) in &lexeme.positions {
            if terms.iter().any(|&i| accepts(i, weight)) {
                hits.push(Hit {
                    position,
                    weight,
                    entry,
                });
            }
        }
        operands.push(terms);
    }
    hits.sort_unstable();

    let mut latest = vec![0; query.0.len()];
    let mut previous_left = 0;
    let mut score = 0.0;
    let mut covers = 0;
    let mut distance = 0.0;
    let mut previous = 0.0;
    for (end, hit) in hits.iter().enumerate() {
        for &i in &operands[hit.entry] {
            if accepts(i, hit.weight) {
                latest[i] = end + 1;
            }
        }
        // The earliest last occurrence is the tightest left boundary.
        // Its one-based index advances exactly when a new cover closes.
        let left = *latest.iter().min().unwrap();
        if left <= previous_left {
            continue;
        }
        previous_left = left;
        score += cover_score(&hits[left - 1..=end]);
        let center = (f64::from(hits[left - 1].position) + f64::from(hit.position)) / 2.0;
        if covers > 0 && center > previous {
            distance += 1.0 / (center - previous);
        }
        previous = center;
        covers += 1;
    }
    if covers == 0 {
        return Ok(0.0);
    }

    let unique = vector.0.len() as f64;
    if normalization & 1 != 0 {
        score /= (length as f64 + 1.0).ln();
    }
    if normalization & 2 != 0 {
        score /= length as f64;
    }
    if normalization & 4 != 0 && distance > 0.0 {
        score /= f64::from(covers) / distance;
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
