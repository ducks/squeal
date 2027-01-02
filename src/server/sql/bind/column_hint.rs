use super::{Column, SqlError};

const MAX_DISTANCE: usize = 3;

// Compare decoded identifier characters, keeping one row of the edit matrix.
// Once all entries exceed the bound, later rows cannot recover.
fn distance(actual: &str, requested: &[char], limit: usize) -> Option<usize> {
    if actual.chars().count().abs_diff(requested.len()) > limit {
        return None;
    }
    let mut costs: Vec<_> = (0..=requested.len()).collect();
    for (i, ch) in actual.chars().enumerate() {
        let mut diagonal = costs[0];
        costs[0] = i + 1;
        let mut best = costs[0];
        for (j, &wanted) in requested.iter().enumerate() {
            let next = (diagonal + usize::from(ch != wanted)).min(1 + costs[j].min(costs[j + 1]));
            diagonal = costs[j + 1];
            costs[j + 1] = next;
            best = best.min(next);
        }
        if best > limit {
            return None;
        }
    }
    let result = costs[requested.len()];
    (result <= limit).then_some(result)
}

pub(in crate::sql) fn missing(
    columns: &[Column],
    visible: Option<&[usize]>,
    qualifier: Option<&str>,
    name: &str,
) -> SqlError {
    let message = match qualifier {
        Some(q) => format!("column {q}.{name} does not exist"),
        None => format!("column \"{name}\" does not exist"),
    };
    let error = SqlError::new("42703", message);
    // parse_relation.c uses the byte length of the requested identifier
    // for its half-length cutoff, even when computing Unicode edit costs.
    if name.len() > 63 {
        return error;
    }
    let mut limit = MAX_DISTANCE.min(name.len() / 2);
    let requested = name.chars().collect::<Vec<_>>();
    let mut nearest = Vec::new();
    for (i, column) in columns.iter().enumerate() {
        let Some(alias) = column.qualifier.as_deref() else {
            continue;
        };
        if qualifier.is_some_and(|q| q != alias)
            || (qualifier.is_none() && visible.is_some_and(|set| !set.contains(&i)))
            || matches!(
                column.name.as_str(),
                "" | "ctid" | "tableoid" | "xmin" | "xmax" | "cmin" | "cmax"
            )
        {
            continue;
        }
        if let Some(cost) = distance(&column.name, &requested, limit) {
            if cost < limit {
                nearest.clear();
                limit = cost;
            }
            // Three equally good matches suppress the suggestion.
            if nearest.len() < 3 {
                nearest.push((alias, column.name.as_str()));
            }
        }
    }
    match nearest.as_slice() {
        [(a, x)] => error.hint(format!(
            "Perhaps you meant to reference the column \"{a}.{x}\"."
        )),
        [(a, x), (b, y)] => error.hint(format!(
            "Perhaps you meant to reference the column \"{a}.{x}\" or the column \"{b}.{y}\"."
        )),
        _ => error,
    }
}
