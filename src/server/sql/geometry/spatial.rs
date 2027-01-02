use super::*;

pub(in crate::sql) const POINT: Type = Type::Scalar(Kind::Point);
const POLYGON: Type = Type::Scalar(Kind::Polygon);
const LINE: Type = Type::Scalar(Kind::Line);
const SEGMENT: Type = Type::Scalar(Kind::Lseg);
pub(in crate::sql) const BOX: Type = Type::Scalar(Kind::Box);
const PATH: Type = Type::Scalar(Kind::Path);

pub(in crate::sql) fn bind_op(op: &str, a: Bound, b: Bound, position: usize) -> Result<Bound> {
    let invalid = || {
        SqlError::new(
            "42883",
            format!(
                "operator does not exist: {} {op} {}",
                a.ty.display_name(),
                b.ty.display_name()
            ),
        )
        .at(position)
    };
    let (left, right, ty) = match op {
        "+" | "-" | "*" | "/" => (POINT, POINT, POINT),
        "?-" | "?|" | "<>" | "!=" => (POINT, POINT, Type::Bool),
        "slope" => (POINT, POINT, Type::Float8),
        "[]" if a.ty == BOX => (BOX, Type::Int4, POINT),
        "[]" => (POINT, Type::Int4, Type::Float8),
        "<<" | ">>" | "<<|" | "|>>" | "~=" => (POINT, POINT, Type::Bool),
        "<->" if matches!(b.ty, LINE | SEGMENT | BOX | POLYGON | PATH) => {
            (POINT, b.ty, Type::Float8)
        }
        "<->" if matches!(a.ty, LINE | SEGMENT | PATH) => (a.ty, POINT, Type::Float8),
        "##" if matches!(b.ty, LINE | SEGMENT | BOX) => (POINT, b.ty, POINT),
        "<->" => (POINT, POINT, Type::Float8),
        "<@" if matches!(b.ty, BOX | PATH | LINE | SEGMENT | POLYGON) => (POINT, b.ty, Type::Bool),
        "@>" if a.ty == BOX => (BOX, POINT, Type::Bool),
        _ => return Err(invalid()),
    };
    if (a.ty != left && a.ty != Type::Unknown)
        || (b.ty != right && b.ty != Type::Unknown && !(op == "[]" && b.ty == Type::Int2))
    {
        return Err(invalid());
    }
    let label = if op == "[]" {
        a.label.clone()
    } else {
        "?column?".into()
    };
    let mut a = bind::coerce(a, left)?;
    let mut b = bind::coerce(b, right)?;
    if op == "<->" && polygon::constant(&a) && matches!(b.kind, bind::Kind::Column(_)) {
        std::mem::swap(&mut a, &mut b);
    }
    if matches!(op, "<->" | "<@") && polygon::constant(&b) && matches!(b.ty, POINT | BOX) {
        b.kind = bind::Kind::Literal(bind::evaluate(
            &b,
            &[],
            &[],
            crate::sql::EvaluationContext::default(),
        )?);
    }
    Ok(Bound {
        kind: bind::Kind::Binary(op.into(), Box::new(a), Box::new(b)),
        ty,
        label,
    })
}

pub(in crate::sql) fn coordinates(text: &str) -> Result<[f64; 2]> {
    Ok(reader(text, "point").pair()?.map(Float8::get))
}

pub(in crate::sql) fn bounds(text: &str) -> Result<[[f64; 2]; 2]> {
    let (_, pts) = reader(text, "box").path(2, false)?;
    Ok([pts[1].map(Float8::get), pts[0].map(Float8::get)])
}

fn contains(text: &str, p: Point) -> Result<bool> {
    let [low, high] = bounds(text)?;
    Ok((0..2).all(|i| low[i] <= p[i].get() && p[i].get() <= high[i]))
}

fn on_path(text: &str, p: Point) -> Result<bool> {
    let count = text.bytes().filter(|b| *b == b',').count().div_ceil(2);
    let (open, pts) = reader(text, "path").path(count, true)?;
    if !open {
        return projection::contains(p, pts);
    }
    for pair in pts.windows(2) {
        let sum = circle::distance(p, pair[0])?.get() + circle::distance(p, pair[1])?.get();
        if close(sum, circle::distance(pair[0], pair[1])?.get()) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn equal(p: Point, q: Point) -> bool {
    if p.iter().chain(&q).any(|coord| coord.get().is_nan()) {
        p == q
    } else {
        close(p[0].get(), q[0].get()) && close(p[1].get(), q[1].get())
    }
}

pub(in crate::sql) fn evaluate(op: &str, a: Value, b: Value) -> Result<Value> {
    use Kind::{Box, Path, Point};
    let (p, q) = match (&a, &b) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (Value::Scalar(Box, t), Value::Integer(i)) if op == "[]" => {
            let (_, corners) = reader(t, "box").path(2, false)?;
            return Ok(corners
                .get(*i as usize)
                .copied()
                .map_or(Value::Null, |p| Value::Scalar(Point, point(p))));
        }
        (Value::Scalar(Point, t), Value::Integer(i)) if op == "[]" => {
            return Ok(reader(t, "point")
                .pair()?
                .get(*i as usize)
                .copied()
                .map_or(Value::Null, Value::Float8));
        }
        (Value::Scalar(Point, _), Value::Scalar(Kind::Polygon, _)) => {
            return polygon::evaluate(if op == "<@" { "@>" } else { op }, b, a);
        }
        (Value::Scalar(Point, t), Value::Scalar(kind, text))
        | (Value::Scalar(kind, text), Value::Scalar(Point, t))
            if *kind != Point
                && (matches!(op, "<->" | "##") || matches!(kind, Kind::Line | Kind::Lseg)) =>
        {
            return projection::evaluate(op, reader(t, "point").pair()?, *kind, text);
        }
        (Value::Scalar(Point, t), Value::Scalar(Box, rect))
        | (Value::Scalar(Box, rect), Value::Scalar(Point, t)) => {
            return Ok(Value::Bool(contains(rect, reader(t, "point").pair()?)?));
        }
        (Value::Scalar(Point, t), Value::Scalar(Path, path)) => {
            return Ok(Value::Bool(on_path(path, reader(t, "point").pair()?)?));
        }
        (Value::Scalar(Point, t), Value::Scalar(Point, u)) => {
            (reader(t, "point").pair()?, reader(u, "point").pair()?)
        }
        _ => return Err(SqlError::new("XX000", "invalid point operands")),
    };
    let [x, y] = p.map(Float8::get);
    let [u, v] = q.map(Float8::get);
    Ok(Value::Bool(match op {
        "<<" => x + EPSILON < u,
        ">>" => x > u + EPSILON,
        "<<|" => y + EPSILON < v,
        "|>>" => y > v + EPSILON,
        "~=" | "<>" | "!=" => equal(p, q) == (op == "~="),
        "?-" => close(y, v),
        "?|" => close(x, u),
        "slope" => {
            return Ok(Value::Float8(if close(x, u) {
                Float8::new(f64::INFINITY)
            } else if close(y, v) {
                Float8::new(0.)
            } else {
                divide(p[1].subtract(q[1])?, p[0].subtract(q[0])?)?
            }));
        }
        "+" | "-" | "*" | "/" => return Ok(Value::Scalar(Point, point(transform(op, p, q)?))),
        "<->" => return Ok(Value::Float8(circle::distance(p, q)?)),
        _ => return Err(SqlError::new("XX000", "invalid point operator")),
    }))
}

pub(super) fn divide(a: Float8, b: Float8) -> Result<Float8> {
    let Value::Float8(result) =
        crate::sql::product::float_arithmetic("/", Value::Float8(a), Value::Float8(b))?
    else {
        unreachable!()
    };
    Ok(result)
}

pub(super) fn add(a: Float8, b: Float8) -> Result<Float8> {
    a.subtract(Float8::new(-b.get()))
}

pub(super) fn multiply(a: Float8, b: Float8) -> Result<Float8> {
    let product = a.get() * b.get();
    crate::sql::product::check(a.get(), b.get(), product)?;
    Ok(Float8::new(product))
}

// PostgreSQL treats a point as a complex number for multiplication and
// division. Check every intermediate, even when the final value would fit.
pub(super) fn transform(op: &str, [x, y]: Point, [u, v]: Point) -> Result<Point> {
    Ok(match op {
        "+" => [add(x, u)?, add(y, v)?],
        "-" => [x.subtract(u)?, y.subtract(v)?],
        "*" => [
            multiply(x, u)?.subtract(multiply(y, v)?)?,
            add(multiply(x, v)?, multiply(y, u)?)?,
        ],
        "/" => {
            let denominator = add(multiply(u, u)?, multiply(v, v)?)?;
            [
                divide(add(multiply(x, u)?, multiply(y, v)?)?, denominator)?,
                divide(multiply(y, u)?.subtract(multiply(x, v)?)?, denominator)?,
            ]
        }
        _ => return Err(SqlError::new("XX000", "invalid point transform")),
    })
}
