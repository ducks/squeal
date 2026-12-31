use super::*;
use projection::{
    Line, Segment, closest_to_line, crossing, on_line, segment_crossing, segment_slope, zero,
};
use spatial::{POINT, divide, multiply};

const LINE: Type = Type::Scalar(Kind::Line);
const SEGMENT: Type = Type::Scalar(Kind::Lseg);
const BOX: Type = Type::Scalar(Kind::Box);

pub(in crate::sql) fn axis(name: &str) -> Option<Property> {
    match name {
        "\0prefix.?-" | "ishorizontal" | "line_horizontal" => Some(Property::LineHorizontal),
        "\0prefix.?|" | "isvertical" | "line_vertical" => Some(Property::LineVertical),
        _ => None,
    }
}

pub(in crate::sql) fn function(name: &str) -> Option<(&'static str, Type, Type)> {
    Some(match name {
        "line_parallel" | "isparallel" => ("?||", LINE, LINE),
        "line_perp" | "isperp" => ("?-|", LINE, LINE),
        "line_interpt" => ("#", LINE, LINE),
        "line_intersect" => ("?#", LINE, LINE),
        "line_distance" => ("<->", LINE, LINE),
        "inter_lb" => ("?#", LINE, BOX),
        "dist_sl" => ("<->", SEGMENT, LINE),
        "dist_ls" => ("<->", LINE, SEGMENT),
        "inter_sl" => ("?#", SEGMENT, LINE),
        "on_sl" => ("<@", SEGMENT, LINE),
        "close_ls" => ("##", LINE, SEGMENT),
        _ => return None,
    })
}

pub(in crate::sql) fn result(op: &str, l: Type, r: Type) -> Option<Type> {
    match (op, l, r) {
        ("?||" | "?-|" | "?#", LINE, LINE | Type::Unknown)
        | ("?||" | "?-|" | "?#", Type::Unknown, LINE)
        | ("?#", LINE, BOX)
        | ("?#" | "<@", SEGMENT, LINE) => Some(Type::Bool),
        ("<->", LINE, LINE | SEGMENT | Type::Unknown) | ("<->", SEGMENT | Type::Unknown, LINE) => {
            Some(Type::Float8)
        }
        ("#", LINE, LINE | Type::Unknown)
        | ("#", Type::Unknown, LINE)
        | ("##", LINE, SEGMENT | Type::Unknown) => Some(POINT),
        _ => None,
    }
}

pub(in crate::sql) fn binary(op: &str, a: Bound, b: Bound, ty: Type, label: &str) -> Result<Bound> {
    let a = if a.ty == Type::Unknown {
        bind::coerce(a, LINE)?
    } else {
        a
    };
    let b = if b.ty == Type::Unknown {
        bind::coerce(b, if op == "##" { SEGMENT } else { LINE })?
    } else {
        b
    };
    Ok(Bound {
        kind: bind::Kind::Binary(op.to_owned(), Box::new(a), Box::new(b)),
        ty,
        label: label.into(),
    })
}

fn perpendicular([a, b, _]: Line, [u, v, _]: Line) -> Result<bool> {
    if zero(a) || zero(b) || zero(u) || zero(v) {
        return Ok(zero(a) && zero(v) || zero(b) && zero(u));
    }
    Ok(close(divide(multiply(a, u)?, multiply(b, v)?)?.get(), -1.))
}

fn separation([a, b, c]: Line, [u, v, w]: Line) -> Result<Float8> {
    let valid = |k: Float8| !zero(k) && !k.get().is_nan();
    let ratio = if valid(a) && valid(u) {
        divide(a, u)?
    } else if valid(b) && valid(v) {
        divide(b, v)?
    } else {
        Float8::new(1.)
    };
    let numerator = c.subtract(multiply(ratio, w)?)?.get().abs();
    divide(
        Float8::new(numerator),
        circle::distance([a, b], [Float8::new(0.); 2])?,
    )
}

fn compare(op: &str, l: Line, r: Line) -> Result<Value> {
    if op == "?-|" {
        return Ok(Value::Bool(perpendicular(l, r)?));
    }
    let p = crossing(l, r)?;
    Ok(match op {
        "?||" => Value::Bool(p.is_none()),
        "?#" => Value::Bool(p.is_some()),
        "#" => p.map_or(Value::Null, |q| Value::Scalar(Kind::Point, point(q))),
        "<->" => Value::Float8(if p.is_some() {
            Float8::new(0.)
        } else {
            separation(l, r)?
        }),
        _ => return Err(SqlError::new("XX000", "invalid line operator")),
    })
}

fn with_segment(op: &str, line: Line, segment: Segment) -> Result<Value> {
    if op == "?#" {
        return Ok(Value::Bool(segment_crossing(segment, line)?.is_some()));
    }
    if op == "<@" {
        return Ok(Value::Bool(
            on_line(line, segment[0])? && on_line(line, segment[1])?,
        ));
    }
    if op == "##" {
        // Parallel lines have no unique closest point on the segment.
        let [a, b, _] = line;
        let slope = if zero(a) {
            0.
        } else if zero(b) {
            f64::INFINITY
        } else {
            divide(a, Float8::new(-b.get()))?.get()
        };
        if segment_slope(segment, false)?.get() == slope {
            return Ok(Value::Null);
        }
    }
    let (d, q) = closest_to_line(segment, line)?;
    Ok(match op {
        "<->" => Value::Float8(d),
        "##" if d.get().is_nan() => Value::Null,
        "##" => Value::Scalar(Kind::Point, point(q)),
        _ => return Err(SqlError::new("XX000", "invalid line segment operator")),
    })
}

fn intersects_box(line: Line, text: &str) -> Result<bool> {
    let [lo, hi] = spatial::bounds(text)?.map(|p| p.map(Float8::new));
    for corner in [[lo[0], hi[1]], [hi[0], lo[1]]] {
        for other in [lo, hi] {
            if segment_crossing([other, corner], line)?.is_some() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(in crate::sql) fn evaluate(op: &str, a: Value, b: Value) -> Result<Value> {
    let (text, other) = match (a, b) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (Value::Scalar(Kind::Line, t), v) | (v, Value::Scalar(Kind::Line, t)) => (t, v),
        _ => return Err(SqlError::new("XX000", "missing line operand")),
    };
    let line = reader(&text, "line").line()?;
    match other {
        Value::Scalar(Kind::Line, t) => compare(op, line, reader(&t, "line").line()?),
        Value::Scalar(Kind::Lseg, t) => {
            let (_, pts) = reader(&t, "lseg").path(2, true)?;
            with_segment(op, line, [pts[0], pts[1]])
        }
        Value::Scalar(Kind::Box, t) => Ok(Value::Bool(intersects_box(line, &t)?)),
        _ => Err(SqlError::new("XX000", "invalid line operand")),
    }
}
