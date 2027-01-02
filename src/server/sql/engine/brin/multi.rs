//! BRIN minmax-multi keeps disjoint ordered intervals within a value budget.
//! Merging neighboring intervals can admit false positives but never loses a
//! value. The heap rechecks every candidate.
use super::*;
use crate::sql::{discovery::Kind, order::compare};

pub(super) fn options(options: &[(String, String)]) -> Result<Option<u16>> {
    let mut limit = None;
    for (name, value) in options {
        if name != "values_per_range" {
            return Err(SqlError::new(
                "22023",
                format!(r#"unrecognized parameter "{name}""#),
            ));
        }
        if limit.is_some() {
            return Err(SqlError::new(
                "22023",
                format!(r#"parameter "{name}" specified more than once"#),
            ));
        }
        let number = value
            .parse::<f64>()
            .map_err(|_| SqlError::new("22023", "invalid BRIN value budget"))?
            .round_ties_even() as i64;
        if !(8..=256).contains(&number) {
            return Err(SqlError::new(
                "22023",
                format!(r#"value {number} out of bounds for option "{name}""#),
            )
            .detail(r#"Valid values are between "8" and "256"."#));
        }
        limit = Some(number as u16);
    }
    Ok(limit)
}

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Intervals(Vec<(Value, Value)>);

impl Intervals {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + std::mem::size_of_val(self.0.as_slice())
            + self
                .0
                .iter()
                .map(|(a, b)| a.bytes() + b.bytes())
                .sum::<usize>()
    }
    pub(super) fn any(&self, predicate: impl FnMut(&(Value, Value)) -> bool) -> bool {
        self.0.iter().any(predicate)
    }
    pub(super) fn add(&mut self, value: Value, limit: usize) {
        let pos = self
            .0
            .partition_point(|(_, hi)| compare(hi, &value).is_lt());
        if self
            .0
            .get(pos)
            .is_some_and(|(lo, _)| !compare(lo, &value).is_gt())
        {
            return;
        }
        self.0.insert(pos, (value.clone(), value));
        // Each interval consumes up to two endpoint slots.
        if self.0.len() * 2 > limit {
            let pos = self
                .0
                .windows(2)
                .enumerate()
                .min_by_key(|(_, pair)| gap(&pair[0].1, &pair[1].0))
                .expect("at least two intervals")
                .0;
            let (_, end) = self.0.remove(pos + 1);
            self.0[pos].1 = end;
        }
    }
}

// Overflow-safe distances preserve gaps across extreme dates and infinities.
// For domains with no scalar metric we merge the first adjacent pair.
fn gap(a: &Value, b: &Value) -> u128 {
    match (a, b) {
        (Value::Integer(a), Value::Integer(b))
        | (Value::Timestamp(a), Value::Timestamp(b))
        | (Value::Timestamptz(a), Value::Timestamptz(b)) => a.abs_diff(*b).into(),
        (Value::Date(a), Value::Date(b)) => a.abs_diff(*b).into(),
        (Value::PgLsn(a), Value::PgLsn(b)) => a.abs_diff(*b).into(),
        (Value::Scalar(Kind::Interval, a), Value::Scalar(Kind::Interval, b)) => {
            let key = |s: &str| crate::sql::clock_types::comparison_micros(s).unwrap_or_default();
            key(a).abs_diff(key(b))
        }
        (Value::Float4(a), Value::Float4(b)) => (b.get() - a.get()).abs().to_bits().into(),
        (Value::Float8(a), Value::Float8(b)) => (b.get() - a.get()).abs().to_bits().into(),
        _ => 0,
    }
}

#[test]
fn distant_groups_remain_disjoint_after_compaction() {
    let mut values = Intervals::default();
    for i in 0..80 {
        values.add(Value::Integer(i), 8);
        values.add(Value::Integer(1000 + i), 8);
    }
    assert_eq!(values.0.len(), 4);
    for n in 0..1080 {
        let hit = values.any(|(lo, hi)| *lo <= Value::Integer(n) && *hi >= Value::Integer(n));
        assert_eq!(hit, !(80..1000).contains(&n));
    }
}
