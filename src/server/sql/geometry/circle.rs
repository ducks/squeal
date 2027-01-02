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
        ty: if matches!(function, Function::Center | Function::CircleCenter) {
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
        Function::Center | Function::CircleCenter => Value::Scalar(Kind::Point, point(center)),
        Function::Radius => Value::Float8(radius),
        Function::Diameter => Value::Float8(Float8::new(multiply(radius.get(), 2.0)?)),
        Function::CircleArea => Value::Float8(Float8::new(area(radius)?)),
        _ => unreachable!(),
    })
}

// Scale before squaring to match geo_ops.c pg_hypot rounding, including
// the special case where an infinite delta takes precedence over NaN.
pub(in crate::sql) fn distance([x, y]: Point, [u, v]: Point) -> Result<Float8> {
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
use super::spatial::{POINT, add, divide, transform};

pub(in crate::sql) fn candidate(op: &str, left: Type) -> bool {
    match left {
        CIRCLE => matches!(
            op,
            "+" | "-"
                | "*"
                | "/"
                | "<<"
                | ">>"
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
    let transform = matches!(op, "+" | "-" | "*" | "/");
    let rhs = match (a.ty, op, b.ty) {
        (CIRCLE, "+" | "-" | "*" | "/", POINT | Type::Unknown) => POINT,
        (CIRCLE, "<->", CIRCLE | Type::Unknown) => {
            return super::bind(Function::CircleDistance, a, b, "?column?", pos);
        }
        (CIRCLE, "<->" | "@>", POINT) => POINT,
        (CIRCLE, "<->", POLYGON) => POLYGON,
        (_, _, CIRCLE | Type::Unknown) if !transform => CIRCLE,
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
    let mut b = bind::coerce(b, rhs)?;
    if rhs == CIRCLE && super::polygon::constant(&b) {
        b.kind = bind::Kind::Literal(bind::evaluate(&b, &[], &[], EvaluationContext::default())?);
    }
    Ok(Bound {
        kind: bind::Kind::Binary(op.into(), Box::new(a), Box::new(b)),
        ty: if transform {
            CIRCLE
        } else if op == "<->" {
            Type::Float8
        } else {
            Type::Bool
        },
        label: "?column?".into(),
    })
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
        Value::Scalar(Kind::Point, t) if matches!(op, "+" | "-" | "*" | "/") => {
            let q = reader(&t, "point").pair()?;
            let center = transform(op, p, q)?;
            let norm = || distance(q, [Float8::new(0.); 2]);
            let radius = match op {
                "*" => Float8::new(multiply(r.get(), norm()?.get())?),
                "/" => divide(r, norm()?)?,
                _ => r,
            };
            return Ok(value(center, radius));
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

pub(in crate::sql) fn conversion(from: Type, to: Type) -> bool {
    const BOX: Type = Type::Scalar(Kind::Box);
    matches!(
        (from, to),
        (BOX | POLYGON, CIRCLE) | (CIRCLE, BOX | POLYGON)
    )
}

fn value(center: Point, radius: Float8) -> Value {
    Value::Scalar(
        Kind::Circle,
        format!("<{},{}>", point(center), super::show(radius)),
    )
}

pub(super) fn convert(arg: Value) -> Result<Value> {
    match arg {
        Value::Null => Ok(Value::Null),
        Value::Scalar(Kind::Circle, text) => {
            let (p, r) = reader(&text, "circle").circle()?;
            let delta = [divide(r, Float8::new(std::f64::consts::SQRT_2))?; 2];
            Ok(super::box_value([
                transform("-", p, delta)?.map(Float8::get),
                transform("+", p, delta)?.map(Float8::get),
            ]))
        }
        Value::Scalar(Kind::Box, text) => {
            let (_, pts) = reader(&text, "box").path(2, false)?;
            let mut p = transform("+", pts[0], pts[1])?;
            for coord in &mut p {
                *coord = divide(*coord, Float8::new(2.))?;
            }
            Ok(value(p, distance(p, pts[0])?))
        }
        Value::Scalar(Kind::Polygon, text) => {
            let (p, r) = super::polygon::to_circle(&text)?;
            Ok(value(p, r))
        }
        _ => Err(SqlError::new("XX000", "invalid circle conversion")),
    }
}
