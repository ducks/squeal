//! Non-default btree partition comparisons and explicit text collations.
use super::*;
use crate::sql::parser::{IndexClass, RangeDatum as Datum};
use std::cmp::Ordering;
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum Order {
    Oid,
    C,
    Posix,
}

impl Order {
    pub(super) fn suffix(self) -> &'static str {
        match self {
            Self::Oid => " oid_ops",
            Self::C => r#" COLLATE "C""#,
            Self::Posix => r#" COLLATE "POSIX""#,
        }
    }
    pub(super) fn valid(self, ty: Type) -> bool {
        match self {
            Self::Oid => ty == Type::Int4,
            _ => ty == Type::Text,
        }
    }
}

pub(super) fn resolve(
    catalog: &Catalog,
    class: Option<&IndexClass>,
    collation: Option<&str>,
    ty: Type,
) -> Result<Option<Order>> {
    let order = match collation {
        None => None,
        Some(name) if !matches!(name, "C" | "POSIX" | "default") => {
            return Err(SqlError::new(
                "42704",
                format!(r#"collation "{name}" for encoding "UTF8" does not exist"#),
            ));
        }
        Some(_) if ty != Type::Text => {
            return Err(SqlError::new(
                "42804",
                format!("collations are not supported by type {}", ty.display_name()),
            ));
        }
        Some("C") => Some(Order::C),
        Some("POSIX") => Some(Order::Posix),
        _ => None,
    };
    if ty == Type::Int4
        && class.is_some_and(|c| c.name.catalog_visible() && c.name.name == "oid_ops")
    {
        return Ok(Some(Order::Oid));
    }
    btree_class::partition(catalog, class, ty)?;
    Ok(order)
}

impl hash_partition::Partitions {
    pub(super) fn order(&self, parent: &str, i: usize) -> Option<Order> {
        self.orders.get(parent)?.get(&i).copied()
    }
    pub(super) fn compare(&self, parent: &str, a: &[Datum], b: &[Datum]) -> Ordering {
        let Some(orders) = self.orders.get(parent) else {
            return a.cmp(b);
        };
        a.iter()
            .zip(b)
            .enumerate()
            .map(|(i, (x, y))| match (orders.get(&i), x, y) {
                (Some(Order::Oid), Datum::Integer(x), Datum::Integer(y)) => {
                    (*x as u32).cmp(&(*y as u32))
                }
                _ => x.cmp(y),
            })
            .find(|o| !o.is_eq())
            .unwrap_or_else(|| a.len().cmp(&b.len()))
    }
}
