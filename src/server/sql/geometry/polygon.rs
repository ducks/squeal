use super::*;
use spatial::POINT;
const BOX: Type = Type::Scalar(Kind::Box);
const POLYGON: Type = Type::Scalar(Kind::Polygon);
const CIRCLE: Type = Type::Scalar(Kind::Circle);
type XY = [f64; 2];
pub(in crate::sql) type Rect = [XY; 2];

pub(in crate::sql) fn region(ty: Type) -> bool {
    matches!(ty, BOX | POLYGON)
}

fn binary(name: &str, a: Bound, b: Bound, ty: Type, label: &str) -> Bound {
    Bound {
        kind: bind::Kind::Binary(name.into(), Box::new(a), Box::new(b)),
        ty,
        label: label.into(),
    }
}

pub(in crate::sql) fn constant(e: &Bound) -> bool {
    match &e.kind {
        bind::Kind::Literal(_) => true,
        bind::Kind::UnaryMinus(x) | bind::Kind::Cast(x, _) => constant(x),
        bind::Kind::Geometry(Function::Point, x, y) => constant(x) && constant(y),
        bind::Kind::Binary(op, x, y) if matches!(op.as_str(), "box" | "single_box" | "circle") => {
            constant(x) && constant(y)
        }
        _ => false,
    }
}

pub(in crate::sql) fn bind_op(op: &str, a: Bound, b: Bound, pos: usize) -> Result<Bound> {
    let rhs = match (op, b.ty) {
        ("<->", POLYGON | Type::Unknown) if a.ty == POLYGON => POLYGON,
        ("<->", POINT) => POINT,
        ("@>", POINT) => POINT,
        _ if op != "<->" && (b.ty == a.ty || b.ty == Type::Unknown) => a.ty,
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
    if (rhs == BOX || op == "<->" && rhs == POINT) && constant(&b) {
        b.kind = bind::Kind::Literal(bind::evaluate(
            &b,
            &[],
            &[],
            crate::sql::EvaluationContext::default(),
        )?);
    }
    Ok(binary(
        op,
        a,
        b,
        if op == "<->" {
            Type::Float8
        } else {
            Type::Bool
        },
        "?column?",
    ))
}

pub(in crate::sql) fn constructor(name: &str, mut args: Vec<Bound>, pos: usize) -> Result<Bound> {
    let invalid =
        || SqlError::new("42883", format!("unsupported function signature: {name}")).at(pos);
    if args.len() == 1 {
        let property = match (name, args[0].ty) {
            ("polygon", BOX | path::PATH) => Some((Property::ToPolygon, POLYGON)),
            ("path", POLYGON) => Some((Property::ToPath, path::PATH)),
            ("box", POLYGON) => Some((Property::PolygonBox, BOX)),
            ("circle", BOX | POLYGON) => Some((Property::ToCircle, CIRCLE)),
            ("box", CIRCLE) => Some((Property::InscribedBox, BOX)),
            _ => None,
        };
        if let Some((op, ty)) = property {
            return Ok(Bound {
                kind: bind::Kind::GeometryProperty(op, Box::new(args.pop().unwrap())),
                ty,
                label: name.into(),
            });
        }
        match name {
            "polygon" => args.insert(
                0,
                Bound {
                    kind: bind::Kind::Literal(Value::Integer(12)),
                    ty: Type::Int4,
                    label: "?column?".into(),
                },
            ),
            "box" if args[0].ty == Type::Unknown => {
                let mut arg = bind::coerce(args.pop().unwrap(), BOX)?;
                arg.label = name.into();
                return Ok(arg);
            }
            "box" => args.push(Bound {
                kind: bind::Kind::Literal(Value::Null),
                ty: Type::Void,
                label: "?column?".into(),
            }),
            _ => return Err(invalid()),
        }
    }
    let [a, b]: [Bound; 2] = args.try_into().map_err(|_| invalid())?;
    let (left, right, ty) = match name {
        "polygon" => (Type::Int4, CIRCLE, POLYGON),
        "circle" => (POINT, Type::Float8, CIRCLE),
        "box" if b.ty == Type::Void => {
            return Ok(binary("single_box", bind::coerce(a, POINT)?, b, BOX, name));
        }
        "box" => (POINT, POINT, BOX),
        _ => return Err(invalid()),
    };
    Ok(binary(
        name,
        bind::coerce(a, left)?,
        bind::coerce(b, right)?,
        ty,
        name,
    ))
}

pub(in crate::sql) fn construct(op: &str, a: Value, b: Value) -> Result<Value> {
    match (op, a, b) {
        ("single_box", Value::Scalar(Kind::Point, p), _) => {
            Ok(Value::Scalar(Kind::Box, format!("{p},{p}")))
        }
        (_, Value::Null, _) | (_, _, Value::Null) => Ok(Value::Null),
        ("box", Value::Scalar(Kind::Point, p), Value::Scalar(Kind::Point, q)) => Ok(Value::Scalar(
            Kind::Box,
            parse(Kind::Box, &format!("{p},{q}"))?,
        )),
        ("circle", Value::Scalar(Kind::Point, p), Value::Float8(r)) => {
            Ok(Value::Scalar(Kind::Circle, format!("<{p},{}>", show(r))))
        }
        ("polygon", Value::Integer(n), Value::Scalar(Kind::Circle, s)) => {
            let (center, r) = reader(&s, "circle").circle()?;
            if r.get().abs() <= EPSILON {
                return Err(SqlError::new(
                    "0A000",
                    "cannot convert circle with radius zero to polygon",
                ));
            }
            if n < 2 {
                return Err(SqlError::new("22023", "must request at least 2 points"));
            }
            if n > MAX_POINTS as i64 {
                return Err(SqlError::new("54000", "too many points requested"));
            }
            let step = std::f64::consts::TAU / n as f64;
            let mut points = Vec::with_capacity(n as usize);
            for i in 0..n {
                let angle = step * i as f64;
                points.push(point([
                    center[0].subtract(Float8::new(r.get() * angle.cos()))?,
                    center[1].subtract(Float8::new(-r.get() * angle.sin()))?,
                ]));
            }
            Ok(Value::Scalar(
                Kind::Polygon,
                format!("({})", points.join(",")),
            ))
        }
        _ => Err(limit("invalid geometric constructor")),
    }
}

pub(super) fn vertices(s: &str) -> Result<Vec<XY>> {
    let n = s.bytes().filter(|&b| b == b',').count().div_ceil(2);
    let (_, points) = reader(s, "polygon").path(n, false)?;
    let pts: Vec<_> = points.into_iter().map(|p| p.map(Float8::get)).collect();
    if pts.iter().flatten().any(|x| !x.is_finite()) {
        return Err(SqlError::new(
            "0A000",
            "nonfinite polygon predicates are not supported",
        ));
    }
    Ok(pts)
}

fn envelope(pts: &[XY]) -> Rect {
    let mut r = [pts[0]; 2];
    for p in pts {
        for (i, &coordinate) in p.iter().enumerate() {
            r[0][i] = r[0][i].min(coordinate);
            r[1][i] = r[1][i].max(coordinate);
        }
    }
    r
}

pub(in crate::sql) fn bounds(v: &Value) -> Result<Rect> {
    match v {
        Value::Scalar(Kind::Point, s) => Ok([spatial::coordinates(s)?; 2]),
        Value::Scalar(Kind::Box, s) => spatial::bounds(s),
        Value::Scalar(Kind::Circle, s) => {
            let (p, r) = reader(s, "circle").circle()?;
            // The exact circle predicates allow an epsilon beyond tangency.
            // Round bounds outward even when that epsilon is below one ULP.
            let radius = r.get() + EPSILON + 4. * f64::EPSILON * r.get();
            Ok([
                p.map(|v| v.get() - radius - 4. * f64::EPSILON * v.get().abs()),
                p.map(|v| v.get() + radius + 4. * f64::EPSILON * v.get().abs()),
            ])
        }
        Value::Scalar(Kind::Polygon, s) => Ok(envelope(&vertices(s)?)),
        _ => Err(limit("invalid geometric index key")),
    }
}

pub(in crate::sql) fn relation(op: &str, [lo, hi]: Rect, [a, b]: Rect) -> bool {
    match op {
        "<<" => hi[0] < a[0],
        ">>" => lo[0] > b[0],
        "&<" => hi[0] <= b[0],
        "&>" => lo[0] >= a[0],
        "<<|" => hi[1] < a[1],
        "|>>" => lo[1] > b[1],
        "&<|" => hi[1] <= b[1],
        "|&>" => lo[1] >= a[1],
        "&&" => (0..2).all(|i| lo[i] <= b[i] && a[i] <= hi[i]),
        "<@" => (0..2).all(|i| lo[i] >= a[i] && hi[i] <= b[i]),
        "@>" => (0..2).all(|i| lo[i] <= a[i] && hi[i] >= b[i]),
        "~=" => (0..2).all(|i| close(lo[i], a[i]) && close(hi[i], b[i])),
        _ => unreachable!(),
    }
}
fn sub(a: XY, b: XY) -> XY {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: XY, b: XY) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn edges(pts: &[XY]) -> impl Iterator<Item = (XY, XY)> + '_ {
    pts.iter().copied().zip(pts.iter().copied().cycle().skip(1))
}
fn inside(p: XY, pts: &[XY]) -> bool {
    let mut winding = 0;
    for (a, b) in edges(pts) {
        let z = cross(sub(b, a), sub(p, a));
        if z.abs() <= EPSILON
            && (0..2).all(|i| p[i] >= a[i].min(b[i]) - EPSILON && p[i] <= a[i].max(b[i]) + EPSILON)
        {
            return true;
        }
        if a[1] <= p[1] && p[1] < b[1] && z > 0.0 {
            winding += 1;
        }
        if b[1] <= p[1] && p[1] < a[1] && z < 0.0 {
            winding -= 1;
        }
    }
    winding != 0
}
pub(super) fn intersection(a: XY, b: XY, c: XY, d: XY) -> Option<f64> {
    let r = sub(b, a);
    let s = sub(d, c);
    let z = cross(r, s);
    if z == 0.0 {
        return None;
    }
    let t = cross(sub(c, a), s) / z;
    let u = cross(sub(c, a), r) / z;
    ((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&t)).then_some(t)
}
fn lerp(a: XY, b: XY, t: f64) -> XY {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn contains(outer: &[XY], inner: &[XY]) -> bool {
    // A segment may leave a concave polygon even if both endpoints lie inside.
    for (a, b) in edges(inner) {
        if !inside(a, outer) {
            return false;
        }
        let mut cuts = vec![0.0, 1.0];
        cuts.extend(edges(outer).filter_map(|(c, d)| intersection(a, b, c, d)));
        cuts.sort_unstable_by(f64::total_cmp);
        if !cuts
            .windows(2)
            .all(|w| inside(lerp(a, b, (w[0] + w[1]) / 2.), outer))
        {
            return false;
        }
    }
    true
}
fn same(a: &[XY], b: &[XY]) -> bool {
    let n = a.len();
    n == b.len()
        && (0..n).any(|k| {
            [1, n - 1].into_iter().any(|step| {
                a.iter().enumerate().all(|(j, p)| {
                    let q = b[(k + j * step) % n];
                    close(p[0], q[0]) && close(p[1], q[1])
                })
            })
        })
}
pub(super) fn distance(p: XY, pts: &[XY]) -> Result<Float8> {
    if projection::contains(p.map(Float8::new), pts.iter().map(|pt| pt.map(Float8::new)))? {
        return Ok(Float8::new(0.0));
    }
    projection::polygon_distance(p.map(Float8::new), pts)
}
pub(in crate::sql) fn evaluate(op: &str, a: Value, b: Value) -> Result<Value> {
    if a == Value::Null || b == Value::Null {
        return Ok(Value::Null);
    }
    if let Value::Scalar(Kind::Point, s) = &b {
        let p = spatial::coordinates(s)?;
        if let Value::Scalar(Kind::Polygon, t) = &a {
            let pts = vertices(t)?;
            return Ok(if op == "<->" {
                Value::Float8(distance(p, &pts)?)
            } else {
                Value::Bool(projection::contains(
                    p.map(Float8::new),
                    pts.iter().map(|pt| pt.map(Float8::new)),
                )?)
            });
        }
        let [lo, hi] = bounds(&a)?;
        if op == "<->" {
            return Ok(Value::Float8(
                projection::box_projection([lo, hi], p.map(Float8::new))?.0,
            ));
        }
        return Ok(Value::Bool(relation("@>", [lo, hi], [p, p])));
    }
    if op == "<->" {
        if let (Value::Scalar(Kind::Polygon, s), Value::Scalar(Kind::Polygon, t)) = (&a, &b) {
            return path::shape_distance(s, t, true);
        }
        return Err(SqlError::new("XX000", "invalid polygon distance operands"));
    }
    if !relation(op, bounds(&a)?, bounds(&b)?) {
        return Ok(Value::Bool(false));
    }
    if let (Value::Scalar(Kind::Polygon, s), Value::Scalar(Kind::Polygon, t)) = (&a, &b) {
        if matches!(op, "&&" | "@>" | "<@" | "~=") {
            let (a, b) = (vertices(s)?, vertices(t)?);
            if a.len() * b.len() > 1_000_000 {
                return Err(limit("polygon predicate exceeds work limit"));
            }
            return Ok(Value::Bool(match op {
                "&&" => {
                    a.iter().any(|&p| inside(p, &b))
                        || b.iter().any(|&p| inside(p, &a))
                        || edges(&a).any(|(p, q)| {
                            edges(&b).any(|(r, s)| intersection(p, q, r, s).is_some())
                        })
                }
                "@>" => contains(&a, &b),
                "<@" => contains(&b, &a),
                _ => same(&a, &b),
            }));
        }
    }
    Ok(Value::Bool(true))
}
fn limit(msg: &str) -> SqlError {
    SqlError::new("54000", msg.to_string())
}

pub(super) fn to_circle(text: &str) -> Result<(Point, Float8)> {
    let count = text.bytes().filter(|b| *b == b',').count().div_ceil(2);
    let (_, pts) = reader(text, "polygon").path(count, false)?;
    let n = Float8::new(count as f64);
    let mut center = [Float8::new(0.0); 2];
    for &pt in &pts {
        center = spatial::transform("+", center, pt)?;
    }
    for coord in &mut center {
        *coord = spatial::divide(*coord, n)?;
    }
    let mut radius = Float8::new(0.);
    for pt in pts {
        radius = spatial::add(radius, circle::distance(pt, center)?)?;
    }
    Ok((center, spatial::divide(radius, n)?))
}
