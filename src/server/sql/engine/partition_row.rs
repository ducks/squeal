//! Whole-row LIST partition keys with bounded integer record input.
use super::*;
use crate::sql::regclass::quote;

pub(super) fn input(raw: &str, width: usize) -> Result<String> {
    let malformed = || SqlError::new("22P02", format!(r#"malformed record literal: "{raw}""#));
    let fields = raw
        .trim()
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .ok_or_else(malformed)?;
    let mut result = Vec::new();
    for field in fields.split(',') {
        if result.len() == width {
            return Err(malformed());
        }
        result.push(if field.is_empty() {
            String::new()
        } else {
            field
                .trim()
                .parse::<i32>()
                .map_err(|_| malformed())?
                .to_string()
        });
    }
    if result.len() != width {
        return Err(malformed());
    }
    Ok(format!("({})", result.join(",")))
}

pub(super) fn value(slots: &[usize], row: &[Value]) -> Result<String> {
    let fields = slots
        .iter()
        .map(|i| match row.get(*i) {
            Some(Value::Integer(n)) => Ok(n.to_string()),
            Some(Value::Null) => Ok(String::new()),
            _ => Err(limit("invalid row partition key")),
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(format!("({})", fields.join(",")))
}

pub(super) fn expression(
    parent: &str,
    child: Option<&str>,
    whole: bool,
    fields: impl Iterator<Item = String>,
) -> String {
    let ty = quote(parent);
    if whole {
        if let Some(child) = child {
            format!("({}.*)::{ty}", quote(child))
        } else {
            format!("({ty}.*)")
        }
    } else {
        let expr = format!("ROW({})::{ty}", fields.collect::<Vec<_>>().join(", "));
        if child.is_some() {
            expr
        } else {
            format!("({expr})")
        }
    }
}

impl Catalog {
    pub(super) fn row_slots(&self, parent: &str, relation: &str) -> Result<Vec<usize>> {
        let invalid = || limit("invalid row partition metadata");
        let keys = self.range_keys.get(parent).ok_or_else(invalid)?;
        let root = self.tables.get(parent).ok_or_else(invalid)?;
        let table = self.tables.get(relation).ok_or_else(invalid)?;
        if !self.partitions.lists.contains(parent)
            || self.partitions.text_keys.contains_key(parent)
            || self.partitions.range_offsets.contains_key(parent)
            || self.partitions.divisors.contains_key(parent)
            || !keys.iter().eq(root.columns.iter().map(|c| &c.name))
        {
            return Err(invalid());
        }
        keys.iter()
            .map(|k| {
                table
                    .columns
                    .iter()
                    .position(|c| &c.name == k && c.ty == Type::Int4)
                    .ok_or_else(invalid)
            })
            .collect()
    }

    pub(super) fn row_child(&self, parent: &str, key: &str) -> Option<&String> {
        self.partitions
            .text_bounds
            .iter()
            .find_map(|(name, bounds)| {
                (self
                    .partitions
                    .children
                    .get(name)
                    .is_some_and(|(p, ..)| p == parent)
                    && bounds.iter().flatten().any(|b| b == key))
                .then_some(name)
            })
            .or_else(|| self.default_child(parent))
    }
}
