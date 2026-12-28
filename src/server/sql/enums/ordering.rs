use super::{Definition, EnumValue, MAX_LABELS, MAX_NAME, Result, SqlError, quote_name};
use crate::sql::{SearchPath, float4::Float4, parser::AddEnumValue};

// The float4 rank is visible in pg_enum and can be renumbered. Stored values
// use a stable key instead, preserving original integer ordinals and adding
// fractional base-256 digits only when a label is inserted between two others.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Order {
    ordinal: i32,
    suffix: Vec<u8>,
    rank: Float4,
}

fn between(left: &[u8], right: Option<&[u8]>) -> Vec<u8> {
    let mut key = Vec::new();
    let mut upper = right;
    for i in 0.. {
        let low = left.get(i).copied().unwrap_or(0);
        let high = upper.and_then(|v| v.get(i)).map_or(256, |b| u16::from(*b));
        if high > u16::from(low) + 1 {
            key.push(((high + u16::from(low)) / 2) as u8);
            return key;
        }
        key.push(low);
        if high > u16::from(low) {
            upper = None;
        }
    }
    unreachable!()
}

impl Definition {
    pub(super) fn order_bytes(&self) -> usize {
        self.order.iter().map(|key| 48 + key.suffix.len()).sum()
    }

    pub(super) fn order_valid(&self) -> bool {
        self.order.is_empty()
            || (self.order.len() == self.labels.len()
                && self.array_oid.is_some()
                && self.order.iter().all(|entry| {
                    entry.suffix.len() <= MAX_LABELS
                        && entry.suffix.last() != Some(&0)
                        && entry.ordinal.unsigned_abs() <= MAX_LABELS as u32
                        && entry.rank.get().is_finite()
                })
                && self.order.windows(2).all(|pair| {
                    let [a, b] = pair else { unreachable!() };
                    (a.ordinal, &a.suffix) < (b.ordinal, &b.suffix) && a.rank < b.rank
                }))
    }

    pub(in crate::sql) fn sort_order(&self, i: usize) -> Float4 {
        self.order
            .get(i)
            .map_or_else(|| Float4::new((i + 1) as f32), |k| k.rank)
    }

    fn key(&self, i: usize) -> (i32, &[u8]) {
        match self.order.get(i) {
            Some(k) => (k.ordinal, &k.suffix),
            None => (i as i32, &[]),
        }
    }

    pub(in crate::sql) fn position(&self, value: &EnumValue) -> Option<usize> {
        let i = self.labels.iter().position(|label| *label == value.label)?;
        (self.key(i) == (value.ordinal, value.suffix.as_slice())).then_some(i)
    }

    pub(in crate::sql) fn value(&self, oid: u32, i: usize, path: SearchPath) -> Result<EnumValue> {
        let label = &self.labels[i];
        if self
            .label_oids
            .get(i)
            .is_some_and(|id| self.pending.contains(id))
        {
            let prefix = if path == SearchPath::Empty {
                "public."
            } else {
                ""
            };
            return Err(SqlError::new(
                "55P04",
                format!(
                    "unsafe use of new value \"{label}\" of enum type {prefix}{}",
                    quote_name(&self.name)
                ),
            )
            .hint("New enum values must be committed before they can be used."));
        }
        let (ordinal, suffix) = self.key(i);
        Ok(EnumValue {
            oid,
            ordinal,
            suffix: suffix.to_vec(),
            label: label.clone(),
        })
    }

    fn insertion_key(&mut self, i: usize) -> Order {
        if self.order.is_empty() {
            self.order = (0..self.labels.len())
                .map(|n| Order {
                    ordinal: n as i32,
                    suffix: Vec::new(),
                    rank: Float4::new((n + 1) as f32),
                })
                .collect();
        }
        let (ordinal, suffix, rank) = match (self.order[..i].last(), self.order.get(i)) {
            (None, None) => (0, vec![], 1.0),
            (Some(a), None) => (a.ordinal + 1, vec![], a.rank.get() + 1.0),
            (None, Some(b)) => (b.ordinal - 1, vec![], b.rank.get() - 1.0),
            (Some(a), Some(b)) => {
                let ordinal = a.ordinal;
                let suffix = between(
                    &a.suffix,
                    (ordinal == b.ordinal).then_some(b.suffix.as_slice()),
                );
                let mut midpoint = (a.rank.get() + b.rank.get()) / 2.0;
                if midpoint == a.rank.get() || midpoint == b.rank.get() {
                    for (n, item) in self.order.iter_mut().enumerate() {
                        item.rank = Float4::new((n + 1) as f32);
                    }
                    midpoint = i as f32 + 0.5;
                }
                (ordinal, suffix, midpoint)
            }
        };
        Order {
            ordinal,
            suffix,
            rank: Float4::new(rank),
        }
    }

    pub(in crate::sql) fn add_label(
        &mut self,
        change: AddEnumValue,
        id: u32,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<bool> {
        let label = change.label;
        if label.len() > MAX_NAME {
            return Err(
                SqlError::new("42602", format!("invalid enum label \"{label}\""))
                    .detail("Labels must be 63 bytes or less."),
            );
        }
        if self.labels.contains(&label) {
            let message = format!("enum label \"{label}\" already exists");
            if change.if_not_exists {
                notices.push(crate::sql::SqlError::new(
                    "42710",
                    format!("{message}, skipping"),
                ));
                return Ok(false);
            }
            return Err(SqlError::new("42710", message));
        }
        let index = match change.neighbor {
            Some((other, after)) => {
                self.labels
                    .iter()
                    .position(|n| *n == other)
                    .ok_or_else(|| {
                        SqlError::new(
                            "22023",
                            format!("\"{other}\" is not an existing enum label"),
                        )
                    })?
                    + usize::from(after)
            }
            None => self.labels.len(),
        };
        if self.array_oid.is_none() {
            return Err(SqlError::new(
                "0A000",
                "legacy enum has no reserved label identities",
            ));
        }
        if self.labels.len() >= MAX_LABELS {
            return Err(SqlError::new("54000", "enum label count limit exceeded"));
        }
        let key = self.insertion_key(index);
        self.order.insert(index, key);
        self.labels.insert(index, label);
        self.label_oids.insert(index, id);
        Ok(true)
    }
}
