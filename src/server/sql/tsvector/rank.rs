use super::TsVector;
use crate::sql::{
    tsquery::{Node, TsQuery},
    types::{Result, SqlError},
};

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

    let structured = query
        .1
        .iter()
        .any(|node| !matches!(node, Node::Word(_) | Node::And));
    if structured
        && (query.1.contains(&Node::Not)
            || hits.len().saturating_pow(2).saturating_mul(query.0.len()) > 1_000_000)
    {
        return Err(SqlError::new("0A000", "unsupported cover density search"));
    }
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
        let left = if structured {
            // For mixed boolean and phrase trees a last occurrence alone does
            // not prove a cover. Advance both edges of a minimal hit window.
            let mut start = previous_left;
            while start <= end && covers_query(&hits[start..=end], vector, query) {
                start += 1;
            }
            start
        } else {
            *latest.iter().min().unwrap()
        };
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

fn covers_query(hits: &[Hit], vector: &TsVector, query: &TsQuery) -> bool {
    let mut entries = std::collections::BTreeMap::<usize, Vec<(u16, u8)>>::new();
    for hit in hits {
        entries
            .entry(hit.entry)
            .or_default()
            .push((hit.position, hit.weight));
    }
    let window = TsVector(
        entries
            .into_iter()
            .map(|(i, positions)| super::Lexeme {
                word: vector.0[i].word.clone(),
                positions,
            })
            .collect(),
    );
    super::matching::matches(&window, query)
}

pub(super) fn frequency(vector: &TsVector, query: &TsQuery, flags: i32) -> Result<f32> {
    if query.0.is_empty() || vector.0.is_empty() {
        return Ok(0.0);
    }
    if flags != 0
        || query
            .1
            .iter()
            .any(|n| matches!(n, Node::Not | Node::Phrase(_)))
    {
        return Err(SqlError::new("0A000", "unsupported rank operation"));
    }
    let mut terms = query.0.iter().collect::<Vec<_>>();
    terms.sort_by_key(|t| &t.word);
    terms.dedup_by_key(|t| &t.word);
    let terms = &terms;
    let entries = |i: usize| {
        vector.0.iter().filter(move |l| {
            l.word == terms[i].word || terms[i].prefix && l.word.starts_with(&terms[i].word)
        })
    };
    if query.1.last() == Some(&Node::And) && terms.len() > 1 {
        if terms.len() != 2 {
            return Err(SqlError::new("0A000", "unsupported multi-operand AND rank"));
        }
        let mut score = 0.0;
        let mut pairs = 0;
        for a in entries(0) {
            for b in entries(1) {
                if a.positions.is_empty() || b.positions.is_empty() {
                    return Err(SqlError::new(
                        "0A000",
                        "ranking stripped conjunctions is unsupported",
                    ));
                }
                for &(x, w) in &a.positions {
                    for &(y, v) in &b.positions {
                        pairs += 1;
                        if pairs > 1_000_000 {
                            return Err(super::capacity());
                        }
                        let d = f64::from(x.abs_diff(y));
                        if d == 0.0 {
                            continue;
                        }
                        let proximity = if d > 100.0 {
                            1e-30
                        } else {
                            1.0 / (1.005 + 0.05 * (d / 1.5 - 2.0).exp())
                        };
                        let p = (f64::from(WEIGHTS[w as usize])
                            * f64::from(WEIGHTS[v as usize])
                            * proximity)
                            .sqrt();
                        score += p * (1.0 - score);
                    }
                }
            }
        }
        return Ok(if pairs == 0 { 1e-20 } else { score as f32 });
    }
    let mut score = 0.0;
    for i in 0..terms.len() {
        for entry in entries(i) {
            let mut sum = 0.0;
            let mut best = 0.0;
            let mut discount = 0.0;
            let positions = if entry.positions.is_empty() {
                &[(0, 0)][..]
            } else {
                &entry.positions
            };
            for (j, &(_, weight)) in positions.iter().enumerate() {
                let weight = f64::from(WEIGHTS[weight as usize]);
                let contribution = weight / ((j + 1) * (j + 1)) as f64;
                sum += contribution;
                if weight > best {
                    best = weight;
                    discount = contribution;
                }
            }
            score += (sum + best - discount) / (std::f64::consts::PI.powi(2) / 6.0);
        }
    }
    Ok((score / terms.len() as f64) as f32)
}
