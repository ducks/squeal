use super::*;
use crate::sql::engine::operator_data::OPERATORS;

// PostgreSQL installs range bounds before lengths. Replacing a statistic
// preserves its position even if the import arguments come in another order.
const KINDS: [(u8, usize); 7] = [(1, 3), (2, 5), (3, 6), (4, 7), (5, 9), (7, 12), (6, 10)];

pub(super) fn ordered(mut order: [u8; 5], fields: &Fields) -> Result<[u8; 5]> {
    for (i, &kind) in order.iter().enumerate() {
        if kind != 0
            && (order[..i].contains(&0)
                || order[..i].contains(&kind)
                || !KINDS
                    .iter()
                    .any(|&(k, n)| k == kind && fields[n] != Value::Null))
        {
            return Err(limit("invalid statistics slot order"));
        }
    }
    for (k, n) in KINDS {
        if fields[n] != Value::Null && !order.contains(&k) {
            let slot = order.iter_mut().find(|s| **s == 0).ok_or_else(|| {
                SqlError::new("XX000", "maximum number of statistics slots exceeded: 5")
            })?;
            *slot = k;
        }
    }
    Ok(order)
}
fn operator(ty: Type, name: &str) -> Result<u32> {
    let oid = match ty {
        Type::Int4Range | Type::Range(_) => 3831,
        Type::Int4MultiRange | Type::MultiRange(_) => 4537,
        Type::Array(_) => 2277,
        Type::Varchar(_) | Type::Collated(_) => 25,
        Type::Enum(_) => 3500,
        _ => ty.oid() as u32,
    };
    OPERATORS
        .iter()
        .find(|op| op.1 == name && op.4[..3] == [oid, oid, 16])
        .map(|op| op.0)
        .ok_or_else(|| SqlError::new("0A000", "unsupported statistics operator"))
}
fn numbers(v: &Value) -> Value {
    Value::Array(Box::new(array::Array {
        element: Element::Float4,
        dimensions: vec![array::Dimension {
            length: 1,
            lower: 1,
        }],
        values: vec![v.clone()],
    }))
}

pub(super) fn row(
    oid: u32,
    column: usize,
    inherited: bool,
    ty: Type,
    order: [u8; 5],
    fields: Fields,
) -> Result<Vec<Value>> {
    let ty = match ty {
        Type::Domain(d) => d.base(),
        _ => ty,
    };
    let collation = if ty == Type::TsVector {
        100
    } else {
        system_catalogs::collation(ty)
    };
    let mut row = vec![
        Value::Integer(oid.into()),
        Value::Integer(column as i64 + 1),
        Value::Bool(inherited),
    ];
    row.extend_from_slice(&fields[..3]);
    row.resize(21, Value::Integer(0));
    row.resize(31, Value::Null);
    for (i, kind) in ordered(order, &fields)?.into_iter().enumerate() {
        let (op, coll, nums, vals) = match kind {
            0 => continue,
            1 => (
                operator(ty, "=")?,
                collation,
                fields[4].clone(),
                fields[3].clone(),
            ),
            2 => (
                operator(ty, "<")?,
                collation,
                Value::Null,
                fields[5].clone(),
            ),
            3 => (
                operator(ty, "<")?,
                collation,
                numbers(&fields[6]),
                Value::Null,
            ),
            4 | 5 => {
                let e = element("most_common_elems", ty)
                    .ok_or_else(|| limit("missing statistics element"))?;
                let op = operator(e.ty(), "=")?;
                if kind == 4 {
                    (op, collation, fields[8].clone(), fields[7].clone())
                } else {
                    (op, collation, fields[9].clone(), Value::Null)
                }
            }
            6 => (
                operator(Type::Float8, "<")?,
                0,
                numbers(&fields[11]),
                fields[10].clone(),
            ),
            7 => (0, 0, Value::Null, fields[12].clone()),
            _ => return Err(limit("invalid statistic kind")),
        };
        row[6 + i] = Value::Integer(kind.into());
        row[11 + i] = Value::Integer(op.into());
        row[16 + i] = Value::Integer(coll.into());
        row[21 + i] = nums;
        row[26 + i] = vals;
    }
    Ok(row)
}
pub(super) fn table(rows: Vec<Vec<Value>>) -> Table {
    let mut columns = vec![
        ("starelid", Type::Oid),
        ("staattnum", Type::Int2),
        ("stainherit", Type::Bool),
        ("stanullfrac", Type::Float4),
        ("stawidth", Type::Int4),
        ("stadistinct", Type::Float4),
    ];
    let mut names = Vec::new();
    for (prefix, ty) in [
        ("stakind", Type::Int2),
        ("staop", Type::Oid),
        ("stacoll", Type::Oid),
        ("stanumbers", Type::Array(Element::Float4)),
        ("stavalues", Type::AnyArray),
    ] {
        for i in 1..=5 {
            names.push((format!("{prefix}{i}"), ty));
        }
    }
    columns.extend(names.iter().map(|(n, t)| (n.as_str(), *t)));
    column_catalogs::relation("pg_statistic", &columns, rows)
}
