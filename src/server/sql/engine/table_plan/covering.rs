use super::*;
use crate::sql::settings::ScanSettings;
use std::cmp::Ordering;

pub(super) enum Scan<'a> {
    Prefix {
        key: &'a primary_key::Definition,
        bitmap: bool,
        op: &'a str,
        pairs: &'a [Bound],
        values: Vec<i64>,
    },
    Exact {
        index: &'a ordered_index::Definition,
        terms: Vec<&'a Bound>,
        values: Vec<&'a Value>,
    },
}

fn term(expr: &Bound) -> Option<(usize, &Value)> {
    let Kind::Binary(_, left, right) = &expr.kind else {
        return None;
    };
    let (Kind::Column(i), Kind::Literal(v)) = (&left.kind, &right.kind) else {
        return None;
    };
    Some((*i, v))
}

impl<'a> Scan<'a> {
    pub(super) fn resolve(
        t: &'a Table,
        filters: &[&'a Bound],
        s: ScanSettings,
        limited: bool,
    ) -> Option<Self> {
        let only = s.indexscan && s.indexonlyscan;
        if let [filter] = filters {
            if let Kind::RowCompare(op, pairs) = &filter.kind {
                let key = t.primary_key.as_ref()?;
                if !matches!(op.as_str(), "<" | "<=" | ">" | ">=")
                    || key.include.is_empty()
                    || pairs.len() <= key.columns.len()
                    || key.columns.len() + key.include.len() != t.columns.len()
                    || !pairs
                        .iter()
                        .all(|p| matches!(term(p), Some((_, Value::Integer(_)))))
                {
                    return None;
                }
                let values = key
                    .columns
                    .iter()
                    .zip(pairs)
                    .map(|(&col, p)| {
                        let (i, Value::Integer(n)) = term(p)? else {
                            return None;
                        };
                        (col == i
                            && matches!(t.columns[i].ty, Type::Int2 | Type::Int4 | Type::Int8))
                        .then_some(*n)
                    })
                    .collect::<Option<Vec<_>>>()?;
                let bitmap = s.bitmapscan && (!only || (!limited && !t.rows.frozen()));
                return (bitmap || only).then_some(Self::Prefix {
                    key,
                    bitmap,
                    op,
                    pairs,
                    values,
                });
            }
        }
        if !only
            || !t.rows.frozen()
            || filters.is_empty()
            || filters
                .iter()
                .any(|p| !matches!(&p.kind,Kind::Binary(op,..) if op=="="))
        {
            return None;
        }
        t.ordered_indexes.iter().find_map(|index| {
            let payload = index.include.as_ref()?;
            if index.order.is_some()
                || index.predicate.is_some()
                || index.expressions.is_some()
                || filters.len() != index.columns.len()
                || !(0..t.columns.len())
                    .all(|i| index.columns.contains(&i) || payload.columns.contains(&i))
            {
                return None;
            }
            let values = index
                .columns
                .iter()
                .zip(filters)
                .map(|(&c, p)| {
                    let (i, v) = term(p)?;
                    (c == i
                        && matches!(
                            (&t.columns[c].ty, v),
                            (Type::Int2 | Type::Int4 | Type::Int8, Value::Integer(_))
                                | (Type::Name | Type::Text, Value::Text(_))
                        ))
                    .then_some(v)
                })
                .collect::<Option<Vec<_>>>()?;
            Some(Self::Exact {
                index,
                terms: filters.to_vec(),
                values,
            })
        })
    }

    pub(super) fn run(
        &self,
        t: &Table,
        context: EvaluationContext,
        emit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        match self {
            Self::Prefix {
                key,
                op,
                bitmap,
                values,
                ..
            } => {
                let sorted = t.rows.composite(&key.columns);
                let cmp = |row: &[Value]| {
                    key.columns
                        .iter()
                        .map(|&c| {
                            let Value::Integer(n) = row[c] else {
                                unreachable!("integer primary key")
                            };
                            n
                        })
                        .cmp(values.iter().copied())
                };
                // A strict bound on the full row becomes inclusive on its key
                // prefix. The caller rechecks the original predicate.
                let selected = if op.starts_with('<') {
                    &sorted[..sorted.partition_point(|(_, r)| !cmp(r).is_gt())]
                } else {
                    &sorted[sorted.partition_point(|(_, r)| cmp(r).is_lt())..]
                };
                if *bitmap {
                    let mut bits = vec![false; t.rows.len()];
                    for (i, _) in selected {
                        context.check_timeout()?;
                        bits[*i] = true;
                    }
                    for (i, b) in bits.into_iter().enumerate() {
                        if b && !emit(&t.rows[i])? {
                            break;
                        }
                    }
                } else {
                    for (_, row) in selected {
                        if !emit(row)? {
                            break;
                        }
                    }
                }
            }
            Self::Exact { index, values, .. } => {
                let compare = |&slot: &usize| {
                    index
                        .columns
                        .iter()
                        .zip(values)
                        .map(|(&c, v)| {
                            let item = &t.rows[slot][c];
                            if *item == Value::Null {
                                Ordering::Greater
                            } else {
                                item.cmp(v)
                            }
                        })
                        .find(|v| !v.is_eq())
                        .unwrap_or(Ordering::Equal)
                };
                let start = index.positions.partition_point(|pos| compare(pos).is_lt());
                let stop = index.positions.partition_point(|pos| !compare(pos).is_gt());
                let payload = index.include.as_ref().unwrap();
                for n in start..stop {
                    let mut row = vec![Value::Null; t.columns.len()];
                    for (&c, &v) in index.columns.iter().zip(values) {
                        row[c] = v.clone();
                    }
                    for (&c, v) in payload.columns.iter().zip(&payload.payloads[n]) {
                        row[c] = v.clone();
                    }
                    if !emit(&row)? {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn explain(
        &self,
        query: &PreparedSelect<'_>,
        target: &str,
        lines: &mut Vec<String>,
        depth: usize,
    ) -> Result<()> {
        let only = |lines: &mut Vec<String>, name: &str| {
            explain::node(
                lines,
                depth,
                &format!("Index Only Scan using {} on {target}", quote(name)),
            )
        };
        match self {
            Self::Exact { index, terms, .. } => {
                only(lines, &index.name);
                explain::clauses(lines, depth, "Index Cond", terms, &query.plans, None)?;
            }
            Self::Prefix {
                key,
                pairs,
                op,
                bitmap,
                ..
            } => {
                let render = |n: usize, operator: &str| -> Result<String> {
                    let mut left = Vec::new();
                    let mut right = Vec::new();
                    for pair in pairs.iter().take(n) {
                        let Kind::Binary(_, a, b) = &pair.kind else {
                            return Err(explain::unsupported());
                        };
                        left.push(explain::expression(a, &query.plans, false)?);
                        right.push(explain::expression(b, &query.plans, false)?);
                    }
                    Ok(format!(
                        "(ROW({}) {operator} ROW({}))",
                        left.join(", "),
                        right.join(", ")
                    ))
                };
                let filter = render(pairs.len(), op)?;
                let cond = render(
                    key.columns.len(),
                    if op.starts_with('<') { "<=" } else { ">=" },
                )?;
                if *bitmap {
                    explain::node(lines, depth, &format!("Bitmap Heap Scan on {target}"));
                    explain::detail(lines, depth, "Filter", &filter);
                    explain::node(
                        lines,
                        depth + 1,
                        &format!("Bitmap Index Scan on {}", quote(&key.name)),
                    );
                    explain::detail(lines, depth + 1, "Index Cond", &cond);
                } else {
                    only(lines, &key.name);
                    explain::detail(lines, depth, "Index Cond", &cond);
                    explain::detail(lines, depth, "Filter", &filter);
                }
            }
        }
        Ok(())
    }
}
