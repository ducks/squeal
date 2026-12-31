use super::*;
use spatial::{POINT, add, divide, multiply, transform};
pub(in crate::sql) const PATH: Type = Type::Scalar(Kind::Path);
const POLYGON: Type = Type::Scalar(Kind::Polygon);
const BOX: Type = Type::Scalar(Kind::Box);

pub(in crate::sql) fn conversion(from: Type, to: Type) -> bool {
    matches!((from, to), (BOX | PATH, POLYGON) | (POLYGON, BOX | PATH))
}
pub(in crate::sql) fn measure(input: Bound, op: Property, label: &str) -> Bound {
    Bound {
        kind: bind::Kind::GeometryProperty(op, Box::new(input)),
        ty: Type::Float8,
        label: label.into(),
    }
}
fn count(t: &str) -> usize {
    t.bytes().filter(|&c| c == b',').count().div_ceil(2)
}
fn decode(t: &str) -> Result<(bool, Vec<Point>)> {
    reader(t, "path").path(count(t), true)
}

pub(super) fn property(op: Property, input: Value) -> Result<Value> {
    let (kind, t) = match input {
        Value::Null => return Ok(Value::Null),
        Value::Scalar(k, t) => (k, t),
        _ => return Err(SqlError::new("XX000", "invalid geometric input")),
    };
    match (op, kind) {
        (Property::ToPolygon, Kind::Box) => {
            let [lo, hi] = spatial::bounds(&t)?;
            let corners = [lo, [lo[0], hi[1]], hi, [hi[0], lo[1]]];
            Ok(Value::Scalar(
                Kind::Polygon,
                format!("({})", corners.map(|p| point(p.map(Float8::new))).join(",")),
            ))
        }
        (Property::ToPolygon, Kind::Path) => {
            if t.starts_with('[') {
                return Err(SqlError::new(
                    "22023",
                    "open path cannot be converted to polygon",
                ));
            }
            Ok(Value::Scalar(Kind::Polygon, t))
        }
        (Property::ToPath, Kind::Polygon) => Ok(Value::Scalar(Kind::Path, t)),
        (Property::PolygonBox, Kind::Polygon) => {
            Ok(box_value(polygon::bounds(&Value::Scalar(kind, t))?))
        }
        (Property::PathLength, Kind::Path) => {
            let (open, pts) = decode(&t)?;
            let mut length = Float8::new(0.);
            for i in usize::from(open)..pts.len() {
                let prev = if i == 0 { pts.len() - 1 } else { i - 1 };
                length = add(length, circle::distance(pts[prev], pts[i])?)?;
            }
            Ok(Value::Float8(length))
        }
        (Property::Area, Kind::Path) => {
            let (open, pts) = decode(&t)?;
            if open {
                return Ok(Value::Null);
            }
            let mut twice = Float8::new(0.);
            for (p, q) in pts.iter().zip(pts.iter().cycle().skip(1)) {
                twice = add(twice, multiply(p[0], q[1])?)?.subtract(multiply(p[1], q[0])?)?;
            }
            Ok(Value::Float8(divide(
                Float8::new(twice.get().abs()),
                Float8::new(2.),
            )?))
        }
        _ => Err(SqlError::new("XX000", "invalid geometric conversion")),
    }
}
pub(in crate::sql) fn accepts(op: &str, left: Type) -> bool {
    left == PATH
        && matches!(
            op,
            "+" | "-" | "*" | "/" | "=" | "<" | ">" | "<=" | ">=" | "@>"
        )
}
pub(in crate::sql) fn bind_op(op: &str, a: Bound, b: Bound, pos: usize) -> Result<Bound> {
    let (rhs, ty) = match op {
        "+" if b.ty != POINT => (PATH, PATH),
        "+" | "-" | "*" | "/" => (POINT, PATH),
        "@>" => (POINT, Type::Bool),
        _ => (PATH, Type::Bool),
    };
    if b.ty != rhs && b.ty != Type::Unknown {
        return Err(SqlError::new(
            "42883",
            format!("operator does not exist: path {op} {}", b.ty.display_name()),
        )
        .at(pos));
    }
    Ok(Bound {
        kind: bind::Kind::Binary(op.into(), Box::new(a), Box::new(bind::coerce(b, rhs)?)),
        ty,
        label: "?column?".into(),
    })
}
pub(in crate::sql) fn evaluate(op: &str, a: Value, b: Value) -> Result<Value> {
    if a == Value::Null || b == Value::Null {
        return Ok(Value::Null);
    }
    if op == "@>" {
        return spatial::evaluate("<@", b, a);
    }
    let Value::Scalar(Kind::Path, t) = a else {
        unreachable!()
    };
    match b {
        Value::Scalar(Kind::Path, u) => {
            let (n, m) = (count(&t), count(&u));
            Ok(Value::Bool(match op {
                "=" => n == m,
                "<" => n < m,
                ">" => n > m,
                "<=" => n <= m,
                ">=" => n >= m,
                "+" => {
                    if !t.starts_with('[') || !u.starts_with('[') {
                        return Ok(Value::Null);
                    }
                    if n + m > MAX_POINTS {
                        return Err(SqlError::new("54000", "too many points requested"));
                    }
                    return Ok(Value::Scalar(
                        Kind::Path,
                        format!("{},{}", &t[..t.len() - 1], &u[1..]),
                    ));
                }
                _ => unreachable!(),
            }))
        }
        Value::Scalar(Kind::Point, p) => {
            let q = reader(&p, "point").pair()?;
            let (open, pts) = decode(&t)?;
            let body = pts
                .into_iter()
                .map(|p| transform(op, p, q).map(point))
                .collect::<Result<Vec<_>>>()?
                .join(",");
            Ok(Value::Scalar(
                Kind::Path,
                if open {
                    format!("[{body}]")
                } else {
                    format!("({body})")
                },
            ))
        }
        _ => Err(SqlError::new("XX000", "invalid path operand")),
    }
}
