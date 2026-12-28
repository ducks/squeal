use super::*;
use crate::sql::discovery::Kind::OidVector;

pub(super) fn columns(catalog: &Catalog, name: &str) -> Option<Vec<Column>> {
    let t = catalog
        .tables
        .values()
        .find(|t| t.index_names().any(|i| i == name))?;
    let attrs = if let Some(i) = t.primary_key.as_ref().filter(|i| i.name == name) {
        i.columns.iter().chain(&i.include).map(|x| x + 1).collect()
    } else if let Some(i) = t.unique_indexes.iter().find(|i| i.name == name) {
        i.attributes()
    } else if let Some(i) = t.ordered_indexes.iter().find(|i| i.name.as_ref() == name) {
        i.attributes(t.columns.len()).1
    } else if let Some(i) = t.gist_indexes.iter().find(|i| i.name == name) {
        std::iter::once(&i.column)
            .chain(&i.include)
            .map(|x| x + 1)
            .collect()
    } else {
        return None;
    };
    let mut used = BTreeSet::new();
    attrs
        .iter()
        .map(|n| {
            let mut col = t.columns.get(n.checked_sub(1)?)?.clone();
            for k in 1..=attrs.len() {
                if used.insert(col.name.clone()) {
                    return Some(col);
                }
                col.name = format!("{}{k}", t.columns[*n - 1].name);
            }
            None
        })
        .collect()
}

pub(super) fn predicate(t: &Table, name: &str) -> Value {
    let partial = t
        .ordered_indexes
        .iter()
        .find(|i| i.name.as_ref() == name)
        .and_then(|i| i.predicate.as_deref())
        .or_else(|| {
            t.unique_indexes
                .iter()
                .find(|i| i.name == name)
                .and_then(|i| i.predicate.as_deref())
        });
    let expr = partial.map(|s| s.trim().to_owned()).or_else(|| {
        let i = t.gin_indexes.iter().find(|i| i.name == name)?;
        let suffix = i.suffix(&crate::sql::regclass::quote(&t.columns[i.column].name));
        Some(suffix.split_once(" WHERE ")?.1.to_owned())
    });
    expr.map_or(Value::Null, |s| {
        Value::GeneratedExpression(Box::new((s.clone(), s)))
    })
}

fn vector(classes: impl Iterator<Item = Option<i64>>) -> Value {
    classes
        .map(|c| c.map(|n| n.to_string()))
        .collect::<Option<Vec<_>>>()
        .map_or(Value::Null, |v| Value::Scalar(OidVector, v.join(" ")))
}

pub(super) fn bootstrap(rel: u32, key: &[usize]) -> Value {
    vector(key.iter().map(|&num| {
        let ty = crate::sql::regclass::bootstrap::ATTRIBUTES
            .iter()
            .find(|a| a.0 == i64::from(rel) && a.4 == num as i64)?
            .2;
        btree_class::class_oid(ty as i32, None)
    }))
}

// Default operator classes from PostgreSQL 18.7 pg_opclass.
pub(super) fn classes(t: &Table, index: &str, attrs: &[usize]) -> Value {
    vector(attrs.iter().enumerate().map(|(k, n)| {
        let ty = t.columns.get(n.checked_sub(1)?)?.ty;
        let oid = if matches!(ty, Type::Array(_)) {
            2277
        } else {
            ty.oid()
        };
        if let Some(i) = t.gist_indexes.iter().find(|i| i.name == index) {
            return match (i.partitioned, oid) {
                (true, 25 | 1043) => Some(10086),
                (true, 603) => Some(10083),
                (true, 600) => Some(10084),
                (false, 600) => Some(10061),
                (false, 603) => Some(10060),
                _ => None,
            };
        }
        if let Some(i) = t.gin_indexes.iter().find(|i| i.name == index) {
            return match (i.hash, oid) {
                (true, 20) => Some(10021),
                (true, 21) => Some(10019),
                (true, 23) => Some(10020),
                (true, 25 | 1043) => Some(10037),
                (false, 2277) => Some(10064),
                (false, 3614) => Some(10073),
                (false, 3802) => Some(10090),
                _ => None,
            };
        }
        if t.brin_indexes.iter().any(|i| i.name == index) {
            return match oid {
                20 => Some(10098),
                21 => Some(10101),
                23 => Some(10104),
                _ => None,
            };
        }
        let alt = t
            .ordered_indexes
            .iter()
            .find(|i| i.name.as_ref() == index)
            .and_then(|i| i.order.as_ref())
            .and_then(|o| o[k].class);
        btree_class::class_oid(oid, alt)
    }))
}
