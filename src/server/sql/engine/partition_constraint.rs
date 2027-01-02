//! Deparse a partition constraint only when the caller asks for that OID.
//! Keep the same statement snapshot as pg_get_partkeydef, without retaining rows.
use super::*;
use crate::sql::parser::{RangeDatum as Datum, TupleBound};
use crate::sql::regclass::quote;

#[derive(Debug, Default)]
pub(crate) struct Definitions {
    bounds: Box<hash_partition::Partitions>,
    names: BTreeMap<u32, String>,
    keys: BTreeMap<String, (u32, Vec<Key>)>,
}

#[derive(Debug)]
struct Key {
    expr: String,
    ty: Type,
    order: Option<partition_order::Order>,
}

impl Catalog {
    pub(super) fn partition_constraints(&self) -> Definitions {
        let names = self
            .partitions
            .children
            .keys()
            .filter_map(|n| Some((*self.relation_oids.get(n)?, n.clone())))
            .collect();
        let keys = self
            .range_keys
            .iter()
            .filter_map(|(name, keys)| {
                let table = self.tables.get(name)?;
                let columns = keys
                    .iter()
                    .enumerate()
                    .map(|(i, key)| {
                        let ty = table.columns.iter().find(|c| &c.name == key)?.ty;
                        let expr = if keys.len() == 1 {
                            self.partition_key_sql(name, keys, false)
                        } else if let Some(n) = self
                            .partitions
                            .range_offsets
                            .get(name)
                            .and_then(|m| m.get(&i))
                        {
                            n.sql(key, false, self)
                        } else {
                            quote(key)
                        };
                        Some(Key {
                            expr,
                            ty,
                            order: self.partitions.order(name, i),
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some((name.clone(), (*self.relation_oids.get(name)?, columns)))
            })
            .collect();
        Definitions {
            bounds: self.partitions.clone(),
            names,
            keys,
        }
    }
}

pub(super) fn integer(n: i64, ty: Type) -> String {
    match ty {
        Type::Int4 if n >= 0 => n.to_string(),
        Type::Int2 => format!("'{n}'::smallint"),
        Type::Int8 => format!("'{n}'::bigint"),
        _ => format!("'{n}'::integer"),
    }
}

fn literal(value: &Datum, ty: Type) -> String {
    match value {
        Datum::Integer(n) => integer(*n, ty),
        Datum::Text(s) => {
            let text = s.replace("'", "''");
            match ty {
                Type::Bool => text,
                Type::Varchar(_) => format!("'{text}'::character varying"),
                Type::Scalar(crate::sql::discovery::Kind::Money) => format!("'{text}'::money"),
                Type::Character(width) => format!("'{text}'::character({width})"),
                _ => format!("'{text}'::text"),
            }
        }
        _ => unreachable!("infinite bounds do not produce comparisons"),
    }
}

fn combine(parts: &[String], operator: &str) -> String {
    match parts {
        [one] => one.clone(),
        _ => format!("({})", parts.join(operator)),
    }
}

impl Definitions {
    pub(in crate::sql) fn get(&self, oid: u32) -> Option<String> {
        let mut child = self.names.get(&oid)?;
        let mut path = Vec::new();
        while let Some((parent, lo, hi)) = self.bounds.children.get(child) {
            if path.len() >= self.bounds.children.len() {
                return None;
            }
            let (id, keys) = self.keys.get(parent)?;
            let clauses = if self.bounds.roots.contains_key(parent) {
                let args = keys
                    .iter()
                    .map(|k| k.expr.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                vec![format!(
                    "satisfies_hash_partition('{id}'::oid, {lo}, {hi}, {args})"
                )]
            } else {
                let default = self.bounds.defaults.contains(child);
                let siblings: Vec<_> = if default {
                    self.bounds
                        .children
                        .iter()
                        .filter_map(|(name, (p, l, h))| {
                            (p == parent && name != child).then_some((name.as_str(), *l, *h))
                        })
                        .collect()
                } else {
                    vec![(child.as_str(), *lo, *hi)]
                };
                if siblings.is_empty() {
                    Vec::new()
                } else {
                    let parts = if let Some(whole) = self.bounds.row_keys.get(parent) {
                        let expr = partition_row::expression(
                            parent,
                            Some(child),
                            *whole,
                            keys.iter().map(|k| k.expr.clone()),
                        );
                        let mut values = Vec::new();
                        for (name, ..) in siblings {
                            values.extend(
                                self.bounds
                                    .text_bounds
                                    .get(name)?
                                    .iter()
                                    .flatten()
                                    .map(|v| format!("'{v}'::{}", quote(parent))),
                            );
                        }
                        let test = format!("({expr} IS DISTINCT FROM NULL)");
                        let eq = match values.as_slice() {
                            [] => format!("({expr} IS NOT DISTINCT FROM NULL)"),
                            [value] => format!("({expr} = {value})"),
                            _ => format!("({expr} = ANY (ARRAY[{}]))", values.join(", ")),
                        };
                        vec![test, eq]
                    } else if self.bounds.lists.contains(parent) {
                        self.list(&keys[0], siblings, default)
                    } else {
                        self.ranges(keys, siblings, default)
                    };
                    if default {
                        vec![format!("(NOT {})", combine(&parts, " AND "))]
                    } else {
                        parts
                    }
                }
            };
            path.push(clauses);
            child = parent;
        }
        let clauses: Vec<_> = path.into_iter().rev().flatten().collect();
        (!clauses.is_empty()).then(|| combine(&clauses, " AND "))
    }

    fn list(&self, key: &Key, bounds: Vec<(&str, i64, i64)>, default: bool) -> Vec<String> {
        let mut values = Vec::new();
        let mut null = false;
        for (child, lo, hi) in bounds {
            if let Some(text) = self.bounds.text_bounds.get(child) {
                null |= text.contains(&None);
                values.extend(text.iter().flatten().cloned().map(Datum::Text));
            } else {
                values.extend((lo..hi).map(Datum::Integer));
            }
        }
        if default {
            values.sort();
        }
        let expr = &key.expr;
        let test = if null {
            format!("({expr} IS NULL)")
        } else {
            format!("({expr} IS NOT NULL)")
        };
        let cmp = if matches!(key.ty, Type::Varchar(_)) {
            format!("({expr})::text")
        } else {
            expr.clone()
        };
        let equality = match values.as_slice() {
            [] => return vec![test],
            [value] => format!("({cmp} = {})", literal(value, key.ty)),
            _ => {
                let elements = values
                    .iter()
                    .map(|v| literal(v, key.ty))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({expr} = ANY (ARRAY[{elements}]))")
            }
        };
        if null {
            vec![format!("({test} OR {equality})")]
        } else {
            vec![test, equality]
        }
    }

    fn ranges(&self, keys: &[Key], bounds: Vec<(&str, i64, i64)>, default: bool) -> Vec<String> {
        let mut ranges = bounds
            .into_iter()
            .map(|(child, lo, hi)| {
                self.bounds
                    .tuple_bounds
                    .get(child)
                    .cloned()
                    .unwrap_or_else(|| TupleBound {
                        lower: vec![if lo == i64::MIN {
                            Datum::Min
                        } else {
                            Datum::Integer(lo)
                        }],
                        upper: vec![if hi == i64::MAX {
                            Datum::Max
                        } else {
                            Datum::Integer(hi)
                        }],
                    })
            })
            .collect::<Vec<_>>();
        ranges.sort_by(|a, b| a.lower.cmp(&b.lower));
        let mut parts = keys
            .iter()
            .map(|key| format!("({} IS NOT NULL)", key.expr))
            .collect::<Vec<_>>();
        if !default {
            parts.extend(range_terms(keys, &ranges[0]));
        } else {
            let alternatives = ranges
                .iter()
                .map(|range| {
                    let terms = range_terms(keys, range);
                    combine(if terms.is_empty() { &parts } else { &terms }, " AND ")
                })
                .collect::<Vec<_>>();
            parts.push(combine(&alternatives, " OR "));
        }
        parts
    }
}

impl Key {
    fn comparison(&self, op: &str, value: &Datum) -> String {
        let v = literal(value, self.ty);
        let k = &self.expr;
        match self.order {
            None => format!("({k} {op} {v})"),
            Some(partition_order::Order::Oid) => format!("(({k})::oid {op} {v})"),
            Some(order) => format!("(({k})::text {op} {v}{})", order.suffix()),
        }
    }
}
fn range_terms(keys: &[Key], range: &TupleBound) -> Vec<String> {
    let common = range
        .lower
        .iter()
        .zip(&range.upper)
        .take_while(|(a, b)| a == b)
        .count();
    let mut terms = Vec::new();
    for (key, value) in keys.iter().zip(&range.lower).take(common) {
        terms.push(key.comparison("=", value));
    }
    // At the first unequal field, the comparison is settled. An infinite
    // suffix determines whether equality at the last finite field qualifies.
    for (lower, values) in [(true, &range.lower), (false, &range.upper)] {
        let mut prefix = Vec::new();
        let mut alternatives = Vec::new();
        for (i, (key, value)) in keys.iter().zip(values).enumerate().skip(common) {
            if matches!(value, Datum::Min | Datum::Max) {
                break;
            }
            let op = match (lower, values.get(i + 1)) {
                (true, None | Some(Datum::Min)) => ">=",
                (true, _) => ">",
                (false, Some(Datum::Max)) => "<=",
                (false, _) => "<",
            };
            prefix.push(key.comparison(op, value));
            alternatives.push(combine(&prefix, " AND "));
            prefix.pop();
            prefix.push(key.comparison("=", value));
        }
        if !alternatives.is_empty() {
            terms.push(combine(&alternatives, " OR "));
        }
    }
    terms
}
