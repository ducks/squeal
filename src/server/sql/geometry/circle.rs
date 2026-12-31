use super::{Bound, EPSILON, Float8, Function, Kind, Point, bind, close, point, reader};
use crate::sql::types::*;

pub(in crate::sql) fn operator(op: &str) -> Option<Function> {
    Some(match op {
        "=" => Function::CircleEq,
        "!=" | "<>" => Function::CircleNe,
        "<" => Function::CircleLt,
        ">" => Function::CircleGt,
        "<=" => Function::CircleLe,
        ">=" => Function::CircleGe,
        "<->" => Function::CircleDistance,
        _ => return None,
    })
}

pub(in crate::sql) fn bind_unary(
    function: Function,
    input: Bound,
    name: &str,
    position: usize,
) -> Result<Bound> {
    let circle = Type::Scalar(Kind::Circle);
    if input.ty == Type::Unknown && matches!(function, Function::CircleArea | Function::Center) {
        return Err(
            SqlError::new("42725", format!("function {name}(unknown) is not unique")).at(position),
        );
    }
    if input.ty != Type::Unknown && input.ty != circle {
        return Err(
            SqlError::new("42883", format!("{name} requires a circle argument")).at(position),
        );
    }
    Ok(Bound {
        kind: bind::Kind::GeometryProperty(
            super::Property::Circle(function),
            Box::new(bind::coerce(input, circle).map_err(|error| error.at(position))?),
        ),
        ty: if function == Function::Center {
            Type::Scalar(Kind::Point)
        } else {
            Type::Float8
        },
        label: name.into(),
    })
}

fn multiply(x: f64, y: f64) -> Result<f64> {
    let result = x * y;
    crate::sql::product::check(x, y, result)?;
    Ok(result)
}

fn area(radius: Float8) -> Result<f64> {
    multiply(multiply(radius.get(), radius.get())?, std::f64::consts::PI)
}

pub(in crate::sql) fn property(function: Function, input: Value) -> Result<Value> {
    let text = match input {
        Value::Null => return Ok(Value::Null),
        Value::Scalar(Kind::Circle, text) => text,
        _ => return Err(SqlError::new("XX000", "invalid circle operand")),
    };
    let (center, radius) = reader(&text, "circle").circle()?;
    Ok(match function {
        Function::Center => Value::Scalar(Kind::Point, point(center)),
        Function::Radius => Value::Float8(radius),
        Function::Diameter => Value::Float8(Float8::new(multiply(radius.get(), 2.0)?)),
        Function::CircleArea => Value::Float8(Float8::new(area(radius)?)),
        _ => unreachable!(),
    })
}

// Scale before squaring to match geo_ops.c pg_hypot rounding, including
// the special case where an infinite delta takes precedence over NaN.
pub(super) fn distance([x, y]: Point, [u, v]: Point) -> Result<Float8> {
    let dx = x.subtract(u)?.get().abs();
    let dy = y.subtract(v)?.get().abs();
    if dx.is_infinite() || dy.is_infinite() {
        return Ok(Float8::new(f64::INFINITY));
    }
    if dx.is_nan() || dy.is_nan() {
        return Ok(Float8::new(f64::NAN));
    }
    let (large, small) = if dx < dy { (dy, dx) } else { (dx, dy) };
    if small == 0.0 {
        return Ok(Float8::new(large));
    }
    let ratio = small / large;
    Ok(Float8::new(multiply(large, (1.0 + ratio * ratio).sqrt())?))
}

pub(super) fn evaluate(function: Function, a: &str, b: &str) -> Result<Value> {
    let (p, r) = reader(a, "circle").circle()?;
    let (q, s) = reader(b, "circle").circle()?;
    if function == Function::CircleDistance {
        let centers = distance(p, q)?;
        let radii = r.subtract(Float8::new(-s.get()))?;
        let gap = centers.subtract(radii)?;
        return Ok(Value::Float8(if gap.get() < 0.0 {
            Float8::new(0.0)
        } else {
            gap
        }));
    }
    // Every area comparison is false for NaN, including inequality.
    let (x, y) = (area(r)?, area(s)?);
    Ok(Value::Bool(match function {
        Function::CircleEq => close(x, y),
        Function::CircleNe => x != y && (x - y).abs() > EPSILON,
        Function::CircleLt => x + EPSILON < y,
        Function::CircleGt => x > y + EPSILON,
        Function::CircleLe => x <= y + EPSILON,
        Function::CircleGe => x + EPSILON >= y,
        _ => unreachable!(),
    }))
}

const CIRCLE: Type = Type::Scalar(Kind::Circle);
const POLYGON: Type = Type::Scalar(Kind::Polygon);
use super::spatial::POINT;

pub(in crate::sql) fn candidate(op: &str, left: Type) -> bool {
    match left {
        CIRCLE => matches!(
            op,
            "<<" | ">>"
                | "&<"
                | "&>"
                | "<<|"
                | "|>>"
                | "&<|"
                | "|&>"
                | "~="
                | "&&"
                | "<@"
                | "@>"
                | "<->"
        ),
        POINT => matches!(op, "<@" | "<->"),
        POLYGON => op == "<->",
        _ => false,
    }
}

pub(in crate::sql) fn bind_relation(op: &str, a: Bound, b: Bound, pos: usize) -> Result<Bound> {
    let rhs = match (a.ty, op, b.ty) {
        (CIRCLE, "<->", CIRCLE | Type::Unknown) => {
            return super::bind(Function::CircleDistance, a, b, "?column?", pos);
        }
        (CIRCLE, "<->" | "@>", POINT) => POINT,
        (CIRCLE, "<->", POLYGON) => POLYGON,
        (_, _, CIRCLE | Type::Unknown) => CIRCLE,
        _ => {
            return Err(SqlError::new(
                "42883",
                format!(
                    "operator does not exist: {} {op} {}",
                    a.ty.display_name(),
                    b.ty.display_name()
                ),
            )
            .at(pos));
        }
    };
    Ok(Bound {
        kind: bind::Kind::Binary(op.into(), Box::new(a), Box::new(bind::coerce(b, rhs)?)),
        ty: if op == "<->" {
            Type::Float8
        } else {
            Type::Bool
        },
        label: "?column?".into(),
    })
}

fn add(x: Float8, y: Float8) -> Result<Float8> {
    x.subtract(Float8::new(-y.get()))
}

fn relation(op: &str, (p, r): (Point, Float8), (q, s): (Point, Float8)) -> Result<bool> {
    let axis = usize::from(op.contains('|'));
    let (x, y) = (p[axis], q[axis]);
    Ok(match op {
        "~=" => {
            let same_point = if p.iter().chain(&q).any(|v| v.get().is_nan()) {
                p == q
            } else {
                (0..2).all(|i| close(p[i].get(), q[i].get()))
            };
            same_point && (r == s || close(r.get(), s.get()))
        }
        "&&" => distance(p, q)?.get() <= add(r, s)?.get() + EPSILON,
        "@>" => distance(p, q)?.get() <= r.subtract(s)?.get() + EPSILON,
        "<@" => distance(p, q)?.get() <= s.subtract(r)?.get() + EPSILON,
        "<<" | "<<|" => add(x, r)?.get() + EPSILON < y.subtract(s)?.get(),
        ">>" | "|>>" => x.subtract(r)?.get() > add(y, s)?.get() + EPSILON,
        "&<" | "&<|" => add(x, r)?.get() <= add(y, s)?.get() + EPSILON,
        "&>" | "|&>" => x.subtract(r)?.get() + EPSILON >= y.subtract(s)?.get(),
        _ => return Err(SqlError::new("XX000", "invalid circle relation")),
    })
}

pub(in crate::sql) fn spatial(op: &str, a: Value, b: Value) -> Result<Value> {
    let (text, other) = match (a, b) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (Value::Scalar(Kind::Circle, t), v) | (v, Value::Scalar(Kind::Circle, t)) => (t, v),
        _ => return Err(SqlError::new("XX000", "expected circle operand")),
    };
    let (p, r) = reader(&text, "circle").circle()?;
    let d = match other {
        Value::Scalar(Kind::Circle, t) => {
            return Ok(Value::Bool(relation(
                op,
                (p, r),
                reader(&t, "circle").circle()?,
            )?));
        }
        Value::Scalar(Kind::Point, t) => distance(p, reader(&t, "point").pair()?)?,
        Value::Scalar(Kind::Polygon, t) => {
            super::polygon::distance(p.map(Float8::get), &super::polygon::vertices(&t)?)?
        }
        _ => return Err(SqlError::new("XX000", "invalid circle operand")),
    };
    if op != "<->" {
        return Ok(Value::Bool(d.get() <= r.get()));
    }
    let gap = d.subtract(r)?;
    Ok(Value::Float8(if gap.get() < 0. {
        Float8::new(0.)
    } else {
        gap
    }))
}
