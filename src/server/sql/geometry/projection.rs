// Checked projections using the same line representation as the text codec.
use super::circle::distance;
use super::spatial::{add, divide, multiply};
use super::*;

pub(super) type Line = [Float8; 3];
pub(super) type Segment = [Point; 2];

fn number(v: f64) -> Float8 {
    Float8::new(v)
}
pub(super) fn zero(x: Float8) -> bool {
    close(x.get(), 0.)
}
fn canonical(x: Float8) -> Float8 {
    if x.get() == 0. { number(0.) } else { x }
}

pub(super) fn through([x, y]: Point, slope: Float8) -> Result<Line> {
    let (z, m) = (number(0.), number(-1.));
    if slope.get().is_infinite() {
        return Ok([m, z, x]);
    }
    if slope.get() == 0. {
        return Ok([z, m, y]);
    }
    Ok([slope, m, canonical(y.subtract(multiply(slope, x)?)?)])
}

pub(super) fn crossing([a, b, c]: Line, [u, v, w]: Line) -> Result<Option<Point>> {
    if zero(b) {
        return if zero(v) {
            Ok(None)
        } else {
            crossing([u, v, w], [a, b, c])
        };
    }
    if close(u.get(), multiply(a, divide(v, b)?)?.get()) {
        return Ok(None);
    }
    let x = divide(
        multiply(b, w)?.subtract(multiply(v, c)?)?,
        multiply(a, v)?.subtract(multiply(u, b)?)?,
    )?;
    let y = divide(number(-add(multiply(a, x)?, c)?.get()), b)?;
    Ok(Some([canonical(x), canonical(y)]))
}

pub(super) fn on_line(line: Line, p: Point) -> Result<bool> {
    let [a, b, c] = line;
    Ok(zero(add(add(multiply(a, p[0])?, multiply(b, p[1])?)?, c)?))
}

fn line_projection(line: Line, p: Point) -> Result<(Float8, Point)> {
    let [a, b, _] = line;
    let slope = if zero(a) {
        number(f64::INFINITY)
    } else if zero(b) {
        number(0.)
    } else {
        divide(b, a)?
    };
    let Some(q) = crossing(through(p, slope)?, line)? else {
        return Ok((number(f64::NAN), p));
    };
    Ok((distance(q, p)?, q))
}

pub(super) fn on_segment([a, b]: Segment, p: Point) -> Result<bool> {
    Ok(close(
        distance(p, a)?.get() + distance(p, b)?.get(),
        distance(a, b)?.get(),
    ))
}

pub(super) fn segment_slope([[x, y], [u, v]]: Segment, normal: bool) -> Result<Float8> {
    if close(x.get(), u.get()) {
        return Ok(number(if normal { 0. } else { f64::INFINITY }));
    }
    if close(y.get(), v.get()) {
        return Ok(number(if normal { f64::INFINITY } else { 0. }));
    }
    if normal {
        divide(x.subtract(u)?, v.subtract(y)?)
    } else {
        divide(y.subtract(v)?, x.subtract(u)?)
    }
}

// Snap intersections to matching endpoints to avoid rounding residue.
pub(super) fn segment_crossing(segment: Segment, line: Line) -> Result<Option<Point>> {
    let extended = through(segment[0], segment_slope(segment, false)?)?;
    let Some(q) = crossing(extended, line)? else {
        return Ok(None);
    };
    if !on_segment(segment, q)? {
        return Ok(None);
    }
    Ok(Some(
        segment
            .into_iter()
            .find(|&pt| spatial::equal(pt, q))
            .unwrap_or(q),
    ))
}

// When the lines miss, break ties toward the second endpoint.
pub(super) fn closest_to_line(segment: Segment, line: Line) -> Result<(Float8, Point)> {
    if let Some(q) = segment_crossing(segment, line)? {
        return Ok((number(0.), q));
    }
    let [a, b] = segment;
    let d = line_projection(line, a)?.0;
    let e = line_projection(line, b)?.0;
    Ok(if d.get() < e.get() { (d, a) } else { (e, b) })
}

pub(super) fn segment_projection(segment: Segment, p: Point) -> Result<(Float8, Point)> {
    let normal = through(p, segment_slope(segment, true)?)?;
    let (_, q) = closest_to_line(segment, normal)?;
    Ok((distance(q, p)?, q))
}

fn nearest(segments: impl Iterator<Item = Segment>, p: Point) -> Result<(Float8, Point)> {
    let mut best: Option<(Float8, Point)> = None;
    for edge in segments {
        let candidate = segment_projection(edge, p)?;
        if best.is_none_or(|old| candidate.0 < old.0) {
            best = Some(candidate);
        }
    }
    Ok(best.unwrap_or((number(0.), p)))
}

pub(super) fn box_projection([lo, hi]: polygon::Rect, p: Point) -> Result<(Float8, Point)> {
    if (0..2).all(|i| lo[i] <= p[i].get() && p[i].get() <= hi[i]) {
        return Ok((number(0.), p));
    }
    let lo = lo.map(number);
    let hi = hi.map(number);
    let corners = [[lo[0], hi[1]], [hi[0], lo[1]]];
    nearest(corners.into_iter().flat_map(|c| [[lo, c], [hi, c]]), p)
}

pub(super) fn polygon_distance(p: Point, pts: &[[f64; 2]]) -> Result<Float8> {
    let closure = [pts[0].map(number), pts[pts.len() - 1].map(number)];
    let edges = pts.windows(2).map(|w| [w[0].map(number), w[1].map(number)]);
    Ok(nearest(std::iter::once(closure).chain(edges), p)?.0)
}

pub(super) fn evaluate(op: &str, p: Point, kind: Kind, text: &str) -> Result<Value> {
    let (dist, q) = match kind {
        Kind::Line => {
            let line = reader(text, "line").line()?;
            if op == "<@" {
                return Ok(Value::Bool(on_line(line, p)?));
            }
            line_projection(line, p)?
        }
        Kind::Lseg => {
            let (_, pts) = reader(text, "lseg").path(2, true)?;
            let segment = [pts[0], pts[1]];
            if op == "<@" {
                return Ok(Value::Bool(on_segment(segment, p)?));
            }
            segment_projection(segment, p)?
        }
        Kind::Box => box_projection(spatial::bounds(text)?, p)?,
        Kind::Path => {
            let count = text.bytes().filter(|b| *b == b',').count().div_ceil(2);
            let (open, pts) = reader(text, "path").path(count, true)?;
            let closure = (!open).then(|| [pts[count - 1], pts[0]]);
            nearest(
                closure
                    .into_iter()
                    .chain(pts.windows(2).map(|w| [w[0], w[1]])),
                p,
            )?
        }
        _ => return Err(SqlError::new("XX000", "invalid projection operands")),
    };
    Ok(match op {
        "##" if dist.get().is_nan() => Value::Null,
        "##" => Value::Scalar(Kind::Point, point(q)),
        _ => Value::Float8(dist),
    })
}

// Count crossings of the positive horizontal ray in half units. An endpoint
// on the ray contributes half a crossing. Use directional comparisons rather
// than signum because NaN coordinates are unordered.
pub(super) fn contains(p: Point, pts: impl IntoIterator<Item = Point>) -> Result<bool> {
    let relative = |[x, y]: Point| -> Result<Point> { Ok([x.subtract(p[0])?, y.subtract(p[1])?]) };
    let mut vertices = pts.into_iter();
    let Some(first) = vertices.next() else {
        return Ok(false);
    };
    let mut previous = relative(first)?;
    let mut winding = 0;
    for vertex in vertices.chain(std::iter::once(first)) {
        let [u, v] = previous;
        let [x, y] = relative(vertex)?;
        previous = [x, y];
        if zero(y) {
            if zero(x) {
                return Ok(true);
            }
            if zero(v) {
                if !(x.get() > EPSILON && u.get() > EPSILON
                    || x.get() < -EPSILON && u.get() < -EPSILON)
                {
                    return Ok(true);
                }
            } else if x.get() > EPSILON {
                winding += if v.get() < -EPSILON { 1 } else { -1 };
            }
            continue;
        }
        let direction = if y.get() > EPSILON { 1 } else { -1 };
        if zero(v) {
            if u.get() < -EPSILON {
                continue;
            }
            winding += direction;
            continue;
        }
        if (direction < 0 && v.get() < -EPSILON) || (direction > 0 && v.get() > EPSILON) {
            continue;
        }
        if x.get() < -EPSILON && u.get() <= EPSILON {
            continue;
        }
        if !(x.get() >= -EPSILON && u.get() > EPSILON) {
            let cross = multiply(x.subtract(u)?, y)?.subtract(multiply(y.subtract(v)?, x)?)?;
            if zero(cross) {
                return Ok(true);
            }
            if (direction < 0 && cross.get() < -EPSILON) || (direction > 0 && cross.get() > EPSILON)
            {
                continue;
            }
        }
        winding += 2 * direction;
    }
    Ok(winding != 0)
}
