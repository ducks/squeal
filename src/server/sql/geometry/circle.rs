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
