// A segment keeps its endpoint order even though comparisons use its length.
use super::*;
use circle::distance;
use projection::{crossing, on_segment, segment_projection, segment_slope, through};
use spatial::{POINT, add, divide, equal, transform};

type Segment = [Point; 2];
pub(in crate::sql) const LSEG: Type = Type::Scalar(Kind::Lseg);
pub(in crate::sql) const BOX: Type = Type::Scalar(Kind::Box);

pub(in crate::sql) fn signature(op: &str, a: Type, b: Type) -> Option<Type> {
    Some(match (a, op, b) {
        (LSEG, "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=" | "?||" | "?-|" | "?#", LSEG)
        | (LSEG, "<@" | "?#", BOX)
        | (BOX, "<^" | ">^" | "?#", BOX) => Type::Bool,
        (LSEG, "#", LSEG) | (LSEG, "##", LSEG | BOX) => POINT,
        (LSEG | BOX, "<->", LSEG | BOX) => Type::Float8,
        (BOX, "+" | "-" | "*" | "/", POINT) | (BOX, "#" | "bound_box", BOX) => BOX,
        _ => return None,
    })
}

pub(in crate::sql) fn unary(name: &str, arg: Bound) -> Bound {
    let (property, ty) = match name.trim_start_matches("\0prefix.") {
        "?|" | "isvertical" | "lseg_vertical" => (Property::Vertical, Type::Bool),
        "?-" | "ishorizontal" | "lseg_horizontal" => (Property::Horizontal, Type::Bool),
        "@-@" | "length" | "lseg_length" => (Property::SegmentLength, Type::Float8),
        "diagonal" | "lseg" => (Property::Diagonal, LSEG),
        _ => unreachable!(),
    };
    Bound {
        ty,
        kind: bind::Kind::GeometryProperty(property, Box::new(arg)),
        label: if name.starts_with("\0prefix.") || name == "@-@" {
            "?column?".into()
        } else {
            name.into()
        },
    }
}

fn read(t: &str) -> Result<Segment> {
    let (_, pts) = reader(t, "lseg").path(2, true)?;
    Ok([pts[0], pts[1]])
}
fn box_corners(t: &str) -> Result<Segment> {
    Ok(spatial::bounds(t)?.map(|p| p.map(Float8::new)))
}
fn midpoint([a, b]: Segment) -> Result<Point> {
    let two = Float8::new(2.);
    Ok([
        divide(add(a[0], b[0])?, two)?,
        divide(add(a[1], b[1])?, two)?,
    ])
}

pub(super) fn property(op: Property, text: &str) -> Result<Value> {
    if op == Property::Diagonal {
        let [lo, hi] = box_corners(text)?;
        return Ok(Value::Scalar(
            Kind::Lseg,
            format!("[{},{}]", point(hi), point(lo)),
        ));
    }
    let [a, b] = read(text)?;
    Ok(match op {
        Property::Vertical => Value::Bool(close(a[0].get(), b[0].get())),
        Property::Horizontal => Value::Bool(close(a[1].get(), b[1].get())),
        Property::SegmentLength => Value::Float8(distance(a, b)?),
        Property::Center => Value::Scalar(Kind::Point, point(midpoint([a, b])?)),
        _ => unreachable!(),
    })
}

pub(super) fn intersection(a: Segment, b: Segment) -> Result<Option<Point>> {
    let line = |s: Segment| through(s[0], segment_slope(s, false)?);
    let Some(p) = crossing(line(a)?, line(b)?)? else {
        return Ok(None);
    };
    if !on_segment(a, p)? {
        return Ok(None);
    }
    // Avoid exposing residual roundoff at a shared endpoint.
    let q = a.into_iter().find(|&v| equal(v, p)).unwrap_or(p);
    Ok(on_segment(b, q)?.then_some(q))
}

// Keep the first candidate on ties. The returned point belongs to 'on'.
fn nearest(on: Segment, to: Segment) -> Result<(Float8, Point)> {
    if let Some(p) = intersection(on, to)? {
        return Ok((Float8::new(0.), p));
    }
    let mut best = segment_projection(on, to[0])?;
    let other = segment_projection(on, to[1])?;
    if other.0 < best.0 {
        best = other;
    }
    for p in on {
        let d = segment_projection(to, p)?.0;
        if d < best.0 {
            best = (d, p);
        }
    }
    Ok(best)
}

pub(super) fn segment_distance(a: Segment, b: Segment) -> Result<Float8> {
    Ok(nearest(a, b)?.0)
}

fn projected(d: Float8, p: Point) -> Value {
    if d.get().is_nan() {
        Value::Null
    } else {
        Value::Scalar(Kind::Point, point(p))
    }
}

fn pair(op: &str, a: Segment, b: Segment) -> Result<Value> {
    Ok(match op {
        "=" | "<>" | "!=" => Value::Bool((op == "=") == (equal(a[0], b[0]) && equal(a[1], b[1]))),
        "?||" | "?-|" => Value::Bool(close(
            segment_slope(a, false)?.get(),
            segment_slope(b, op == "?-|")?.get(),
        )),
        "?#" => Value::Bool(intersection(a, b)?.is_some()),
        "#" => intersection(a, b)?.map_or(Value::Null, |p| Value::Scalar(Kind::Point, point(p))),
        "<->" => Value::Float8(segment_distance(a, b)?),
        "##" if segment_slope(a, false)?.get() == segment_slope(b, false)?.get() => Value::Null,
        "##" => {
            let (d, p) = nearest(b, a)?;
            projected(d, p)
        }
        _ => {
            let x = distance(a[0], a[1])?.get();
            let y = distance(b[0], b[1])?.get();
            Value::Bool(match op {
                "<" => x + EPSILON < y,
                ">" => x > y + EPSILON,
                "<=" => x <= y + EPSILON,
                ">=" => x + EPSILON >= y,
                _ => unreachable!(),
            })
        }
    })
}

fn segment_box(op: &str, s: Segment, [lo, hi]: Segment) -> Result<Value> {
    let contains =
        |p: Point| (0..2).all(|i| lo[i].get() <= p[i].get() && p[i].get() <= hi[i].get());
    if op == "<@" {
        return Ok(Value::Bool(s.into_iter().all(contains)));
    }
    let edges = [[lo[0], hi[1]], [hi[0], lo[1]]]
        .into_iter()
        .flat_map(|p| [[lo, p], [hi, p]]);
    let mut hit = s.into_iter().any(contains);
    if !hit {
        for edge in edges.clone() {
            if intersection(edge, s)?.is_some() {
                hit = true;
                break;
            }
        }
    }
    if op == "?#" {
        return Ok(Value::Bool(hit));
    }
    let (d, p) = if hit {
        let p = if op == "##" {
            segment_projection(s, midpoint([lo, hi])?)?.1
        } else {
            s[0]
        };
        (Float8::new(0.), p)
    } else {
        let mut best: Option<(Float8, Point)> = None;
        for edge in edges {
            let next = nearest(edge, s)?;
            if best.is_none_or(|old| next.0 < old.0) {
                best = Some(next);
            }
        }
        best.unwrap()
    };
    Ok(if op == "##" {
        projected(d, p)
    } else {
        Value::Float8(d)
    })
}

fn boxes(op: &str, [lo, hi]: Segment, [a, b]: Segment) -> Result<Value> {
    let overlap =
        (0..2).all(|i| lo[i].get() <= b[i].get() + EPSILON && a[i].get() <= hi[i].get() + EPSILON);
    let combine = |p: Point, q: Point, min: bool| {
        std::array::from_fn(|i| {
            if min {
                p[i].min(q[i]).get()
            } else {
                p[i].max(q[i]).get()
            }
        })
    };
    Ok(match op {
        "<^" => Value::Bool(hi[1].get() <= a[1].get() + EPSILON),
        ">^" => Value::Bool(lo[1].get() + EPSILON >= b[1].get()),
        "<->" => Value::Float8(distance(midpoint([lo, hi])?, midpoint([a, b])?)?),
        "?#" => Value::Bool(overlap),
        "#" if !overlap => Value::Null,
        "#" | "bound_box" => {
            box_value([combine(lo, a, op == "bound_box"), combine(hi, b, op == "#")])
        }
        _ => unreachable!(),
    })
}

pub(in crate::sql) fn evaluate(op: &str, a: Value, b: Value) -> Result<Value> {
    match (a, b) {
        (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
        (Value::Scalar(Kind::Lseg, s), Value::Scalar(Kind::Lseg, t)) => {
            pair(op, read(&s)?, read(&t)?)
        }
        (Value::Scalar(Kind::Lseg, s), Value::Scalar(Kind::Box, t))
        | (Value::Scalar(Kind::Box, t), Value::Scalar(Kind::Lseg, s)) => {
            segment_box(op, read(&s)?, box_corners(&t)?)
        }
        (Value::Scalar(Kind::Box, s), Value::Scalar(Kind::Box, t)) => {
            boxes(op, box_corners(&s)?, box_corners(&t)?)
        }
        (Value::Scalar(Kind::Box, s), Value::Scalar(Kind::Point, t)) => {
            let [lo, hi] = box_corners(&s)?;
            let p = reader(&t, "point").pair()?;
            let mut upper = transform(op, hi, p)?;
            let mut lower = transform(op, lo, p)?;
            if matches!(op, "*" | "/") {
                for i in 0..2 {
                    if upper[i] < lower[i] {
                        std::mem::swap(&mut upper[i], &mut lower[i]);
                    }
                }
            }
            Ok(box_value([lower.map(Float8::get), upper.map(Float8::get)]))
        }
        _ => Err(SqlError::new("XX000", "invalid geometric operands")),
    }
}
