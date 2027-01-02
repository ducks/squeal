//! Small page ranges can retain all distinct network, range or box values.
//! Saturation makes the entire range a candidate until the next rebuild.
use super::*;

const KEEP: usize = 32;

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inclusion {
    values: Vec<Value>,
    saturated: bool,
}

impl Inclusion {
    pub(super) fn add(&mut self, value: &Value) {
        if self.saturated || self.values.contains(value) {
            return;
        }
        if self.values.len() == KEEP {
            self.saturated = true;
            self.values = Vec::new();
        } else {
            self.values.push(value.clone());
        }
    }
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.values.len() * std::mem::size_of::<Value>()
            + self.values.iter().map(Value::bytes).sum::<usize>()
    }
    fn matches(&self, predicate: &Bound, row: &mut [Value]) -> bool {
        self.saturated
            || self.values.iter().any(|value| {
                *row.last_mut().expect("bound slot") = value.clone();
                // On an unexpected evaluation error defer to the heap recheck.
                !matches!(
                    bind::evaluate(predicate, row, &[], EvaluationContext::default()),
                    Ok(Value::Bool(false) | Value::Null)
                )
            })
    }
}
fn supports(oid: i64, op: &str) -> bool {
    match oid {
        10130 => matches!(op, "&&" | ">>=" | "<<=" | "=" | ">>" | "<<"),
        10159 => matches!(
            op,
            "<<" | "&<" | "&&" | "&>" | ">>" | "@>" | "<@" | "-|-" | "=" | "<" | "<=" | ">" | ">="
        ),
        10163 => matches!(
            op,
            "<<" | "&<" | "&&" | "&>" | ">>" | "~=" | "@>" | "<@" | "&<|" | "<<|" | "|>>" | "|&>"
        ),
        _ => false,
    }
}

impl<'a> Probe<'a> {
    pub(super) fn inclusion(table: &'a Table, predicate: &Bound, seqscan: bool) -> Option<Self> {
        let (left, op) = match &predicate.kind {
            Kind::Is(left, None, negate) => (
                left.as_ref(),
                if *negate { "is not null" } else { "is null" },
            ),
            _ => {
                let (op, left, right) = match &predicate.kind {
                    Kind::Binary(op, left, right) => (op.as_str(), left.as_ref(), right.as_ref()),
                    Kind::RangeCall(..) => gist::range::condition(predicate)?,
                    _ => return None,
                };
                if !matches!(right.kind, Kind::Literal(_)) {
                    return None;
                }
                (left, op)
            }
        };
        let arg = match &left.kind {
            Kind::Network(name, args)
                if name == "inet" && args.len() == 1 && args[0].ty == crate::sql::network::CIDR =>
            {
                &args[0]
            }
            _ => left,
        };
        let Kind::Column(slot) = arg.kind else {
            return None;
        };
        let (index, pos) = table.brin_indexes.iter().find_map(|index| {
            index
                .minmax
                .iter()
                .position(|k| {
                    k.column == slot
                        && k.inclusion()
                        && (matches!(op, "is null" | "is not null") || supports(k.oid, op))
                })
                .map(|pos| (index, pos))
        })?;
        let mut row = vec![Value::Null; slot + 1];
        let candidates = index
            .ranges
            .iter()
            .map(|range| {
                if range.pending {
                    return true;
                }
                let group = &range.extrema[pos];
                match op {
                    "is null" => group.has_nulls,
                    "is not null" => group.included.is_some(),
                    _ => group
                        .included
                        .as_deref()
                        .is_some_and(|values| values.matches(predicate, &mut row)),
                }
            })
            .collect();
        Self::choose(index, candidates, seqscan)
    }
}
