// Bounded geometric text I/O following PostgreSQL 18.7 geo_ops.c.
pub(super) mod circle;
pub(super) mod lines;
pub(super) mod path;
pub(super) mod polygon;
mod projection;
pub(super) mod segment;
pub(super) mod spatial;
use super::bind::{self, Bound};
use super::discovery::Kind;
use super::float8::{self, Float8};
use super::functions::Function;
use super::types::*;

type Point = [Float8; 2];
const MAX_POINTS: usize = 10_000;
pub(super) const EPSILON: f64 = 1.0e-6;

fn trim(text: &str) -> &str {
    text.trim_start_matches(|c| matches!(c, ' ' | '\t'..='\r'))
}

fn show(value: Float8) -> String {
    float8::render(value, EvaluationContext::default().extra_float_digits)
}

pub(super) fn point_coordinates(text: &str) -> Result<[Float8; 2]> {
    reader(text, "point").pair()
}

fn point([x, y]: Point) -> String {
    format!("({},{})", show(x), show(y))
}

struct Reader<'a> {
    source: &'a str,
    rest: &'a str,
    name: &'static str,
}

impl Reader<'_> {
    fn invalid(&self) -> SqlError {
        SqlError::new(
            "22P02",
            format!(
                "invalid input syntax for type {}: \"{}\"",
                self.name, self.source
            ),
        )
    }

    fn eat(&mut self, expected: char) -> bool {
        if let Some(rest) = self.rest.strip_prefix(expected) {
            self.rest = trim(rest);
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: char) -> Result<()> {
        if !self.eat(expected) {
            return Err(self.invalid());
        }
        Ok(())
    }

    fn number(&mut self) -> Result<Float8> {
        let end = self
            .rest
            .find(|c: char| c.is_ascii_whitespace() || matches!(c, ',' | ')' | ']' | '}' | '>'))
            .unwrap_or(self.rest.len());
        let (token, rest) = self.rest.split_at(end);
        self.rest = trim(rest);
        float8::input(token).map_err(|e| if e.code == "22P02" { self.invalid() } else { e })
    }

    fn pair(&mut self) -> Result<Point> {
        let parens = self.eat('(');
        let x = self.number()?;
        self.expect(',')?;
        let y = self.number()?;
        if parens {
            self.expect(')')?;
        }
        Ok([x, y])
    }

    fn outer_paren(&self) -> bool {
        self.rest
            .strip_prefix('(')
            .is_some_and(|rest| trim(rest).starts_with('('))
    }

    fn path(&mut self, count: usize, allow_open: bool) -> Result<(bool, Vec<Point>)> {
        let open = allow_open && self.eat('[');
        // One pair of parentheses around a flat coordinate list is also valid.
        let wrapped =
            !open && (self.outer_paren() || self.rest.rfind('(') == Some(0)) && self.eat('(');
        let mut points = Vec::with_capacity(count);
        for _ in 0..count {
            points.push(self.pair()?);
            self.eat(',');
        }
        if wrapped || (open && !self.eat(']')) {
            self.expect(')')?;
        }
        Ok((open, points))
    }

    fn circle(&mut self) -> Result<(Point, Float8)> {
        let wrapped = self.eat('<') || (self.outer_paren() && self.eat('('));
        let center = self.pair()?;
        self.eat(',');
        let radius = self.number()?;
        if radius.get() < 0.0 {
            return Err(self.invalid());
        }
        if wrapped && !self.eat('>') {
            self.expect(')')?;
        }
        Ok((center, radius))
    }

    fn line(&mut self) -> Result<[Float8; 3]> {
        if self.eat('{') {
            let a = self.number()?;
            self.expect(',')?;
            let b = self.number()?;
            self.expect(',')?;
            let c = self.number()?;
            self.expect('}')?;
            if !self.rest.is_empty() {
                return Err(self.invalid());
            }
            if a.get().abs() <= EPSILON && b.get().abs() <= EPSILON {
                return Err(SqlError::new(
                    "22P02",
                    "invalid line specification: A and B cannot both be zero",
                ));
            }
            Ok([a, b, c])
        } else {
            let (_, points) = self.path(2, true)?;
            if !self.rest.is_empty() {
                return Err(self.invalid());
            }
            line_through(points[0], points[1], "22P02")
        }
    }
}

fn line([a, b, c]: [Float8; 3]) -> String {
    format!("{{{},{},{}}}", show(a), show(b), show(c))
}

fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= EPSILON
}

fn line_through(p: Point, q: Point, duplicate_code: &'static str) -> Result<[Float8; 3]> {
    let [x, y] = p.map(Float8::get);
    let [u, v] = q.map(Float8::get);
    // A NaN requires exact equality of both coordinates for duplicate points.
    let duplicate = if [x, y, u, v].iter().any(|n| n.is_nan()) {
        p == q
    } else {
        close(x, u) && close(y, v)
    };
    if duplicate {
        return Err(SqlError::new(
            duplicate_code,
            "invalid line specification: must be two distinct points",
        ));
    }
    let vertical = [-1., 0., x].map(Float8::new);
    if close(x, u) {
        return Ok(vertical);
    }
    let horizontal = [0., -1., y].map(Float8::new);
    if close(y, v) {
        return Ok(horizontal);
    }
    let checked = |a: f64, b: f64, result: f64| -> Result<f64> {
        if result.is_infinite() && a.is_finite() && b.is_finite() {
            return Err(SqlError::new("22003", "value out of range: overflow"));
        }
        Ok(result)
    };
    let dy = checked(y, v, y - v)?;
    let dx = checked(x, u, x - u)?;
    let slope = checked(dy, dx, dy / dx)?;
    if slope.is_infinite() {
        return Ok(vertical);
    }
    if slope == 0.0 {
        if dy != 0.0 && !dx.is_infinite() {
            return Err(SqlError::new("22003", "value out of range: underflow"));
        }
        return Ok(horizontal);
    }
    let product = checked(slope, x, slope * x)?;
    if product == 0.0 && x != 0.0 {
        return Err(SqlError::new("22003", "value out of range: underflow"));
    }
    let c = checked(y, product, y - product)?;
    Ok([slope, -1.0, if c == 0. { 0. } else { c }].map(Float8::new))
}

pub(super) fn parse(kind: Kind, text: &str) -> Result<String> {
    if text.len() > 1024 * 1024 {
        return Err(SqlError::new("54000", "geometric input exceeds byte limit"));
    }
    let name = match kind {
        Kind::Point => "point",
        Kind::Lseg => "lseg",
        Kind::Path => "path",
        Kind::Polygon => "polygon",
        Kind::Line => "line",
        Kind::Circle => "circle",
        Kind::Box => "box",
        _ => unreachable!(),
    };
    let mut reader = Reader {
        source: text,
        rest: trim(text),
        name,
    };
    let output = match kind {
        Kind::Point => point(reader.pair()?),
        Kind::Circle => {
            let (center, radius) = reader.circle()?;
            format!("<{},{}>", point(center), show(radius))
        }
        Kind::Line => line(reader.line()?),
        Kind::Box => {
            let (_, points) = reader.path(2, false)?;
            let (mut high, mut low) = (points[0], points[1]);
            for i in 0..2 {
                if high[i] < low[i] {
                    std::mem::swap(&mut high[i], &mut low[i]);
                }
            }
            format!("{},{}", point(high), point(low))
        }
        Kind::Path | Kind::Polygon | Kind::Lseg => {
            let segment = matches!(kind, Kind::Lseg);
            let count = if segment {
                2
            } else {
                let commas = text.bytes().filter(|&b| b == b',').count();
                if commas % 2 == 0 {
                    return Err(reader.invalid());
                }
                commas.div_ceil(2)
            };
            if count > MAX_POINTS {
                return Err(SqlError::new("54000", "too many points requested"));
            }
            let (open, points) = reader.path(count, !matches!(kind, Kind::Polygon))?;
            let body = points.into_iter().map(point).collect::<Vec<_>>().join(",");
            if open || segment {
                format!("[{body}]")
            } else {
                format!("({body})")
            }
        }
        _ => unreachable!(),
    };
    if !reader.rest.is_empty() {
        return Err(reader.invalid());
    }
    Ok(output)
}

pub(super) fn bind(
    function: Function,
    a: Bound,
    b: Bound,
    name: &str,
    position: usize,
) -> Result<Bound> {
    let (operand, ty) = match function {
        Function::Point => (Type::Float8, Type::Scalar(Kind::Point)),
        Function::Line => (Type::Scalar(Kind::Point), Type::Scalar(Kind::Line)),
        Function::Lseg => (Type::Scalar(Kind::Point), Type::Scalar(Kind::Lseg)),
        Function::LineEq => (Type::Scalar(Kind::Line), Type::Bool),
        Function::CircleDistance => (Type::Scalar(Kind::Circle), Type::Float8),
        Function::CircleEq
        | Function::CircleNe
        | Function::CircleLt
        | Function::CircleGt
        | Function::CircleLe
        | Function::CircleGe => (Type::Scalar(Kind::Circle), Type::Bool),
        _ => unreachable!(),
    };
    for input in [a.ty, b.ty] {
        if input != Type::Unknown
            && input != operand
            && !(operand == Type::Float8
                && matches!(
                    input.numeric_base(),
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Numeric | Type::Float4
                ))
        {
            return Err(SqlError::new("42883", "unsupported geometric operands").at(position));
        }
    }
    Ok(Bound {
        kind: bind::Kind::Geometry(
            function,
            Box::new(bind::coerce(a, operand)?),
            Box::new(bind::coerce(b, operand)?),
        ),
        ty,
        label: name.into(),
    })
}

fn reader<'a>(text: &'a str, name: &'static str) -> Reader<'a> {
    Reader {
        source: text,
        rest: text,
        name,
    }
}

fn line_eq(a: [Float8; 3], b: [Float8; 3]) -> Result<bool> {
    if a.iter().chain(&b).any(|n| n.get().is_nan()) {
        return Ok(a == b);
    }
    // Geometric equality is approximate and proportional, so it cannot
    // use the ordinary scalar ordering or an equality join key.
    let (a, b) = (a.map(Float8::get), b.map(Float8::get));
    let i = usize::from(b[0].abs() <= EPSILON);
    let ratio = a[i] / b[i];
    if ratio.is_infinite() && a[i].is_finite() {
        return Err(SqlError::new("22003", "value out of range: overflow"));
    }
    if ratio == 0.0 && a[i] != 0.0 && b[i].is_finite() {
        return Err(SqlError::new("22003", "value out of range: underflow"));
    }
    for (x, y) in a.into_iter().zip(b) {
        let product = ratio * y;
        if product.is_infinite() && ratio.is_finite() && y.is_finite() {
            return Err(SqlError::new("22003", "value out of range: overflow"));
        }
        if product == 0.0 && ratio != 0.0 && y != 0.0 {
            return Err(SqlError::new("22003", "value out of range: underflow"));
        }
        if !close(x, product) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn evaluate(function: Function, a: Value, b: Value) -> Result<Value> {
    match (function, a, b) {
        (_, Value::Null, _) | (_, _, Value::Null) => Ok(Value::Null),
        (_, Value::Scalar(Kind::Circle, a), Value::Scalar(Kind::Circle, b)) => {
            circle::evaluate(function, &a, &b)
        }
        (Function::Point, Value::Float8(x), Value::Float8(y)) => {
            Ok(Value::Scalar(Kind::Point, point([x, y])))
        }
        (Function::Lseg, Value::Scalar(Kind::Point, p), Value::Scalar(Kind::Point, q)) => {
            Ok(Value::Scalar(Kind::Lseg, format!("[{p},{q}]")))
        }
        (Function::Line, Value::Scalar(Kind::Point, p), Value::Scalar(Kind::Point, q)) => {
            let coeffs = line_through(
                reader(&p, "point").pair()?,
                reader(&q, "point").pair()?,
                "22023",
            )?;
            Ok(Value::Scalar(Kind::Line, line(coeffs)))
        }
        (Function::LineEq, Value::Scalar(Kind::Line, p), Value::Scalar(Kind::Line, q)) => {
            Ok(Value::Bool(line_eq(
                reader(&p, "line").line()?,
                reader(&q, "line").line()?,
            )?))
        }
        _ => Err(SqlError::new("XX000", "invalid geometric operands")),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Property {
    Circle(Function),
    ToPolygon,
    ToPath,
    PolygonBox,
    PathLength,
    PointCount,
    LineHorizontal,
    LineVertical,
    Vertical,
    Horizontal,
    SegmentLength,
    Diagonal,
    ToCircle,
    InscribedBox,
    Width,
    Height,
    Area,
    Center,
}

pub(in crate::sql) fn box_property(name: &str, arg: Bound, pos: usize) -> Result<Bound> {
    let target = Type::Scalar(Kind::Box);
    if arg.ty != target && arg.ty != Type::Unknown {
        return Err(SqlError::new("42883", format!("{name} requires a box argument")).at(pos));
    }
    let property = match name {
        "width" => Property::Width,
        "height" => Property::Height,
        "area" => Property::Area,
        "center" => Property::Center,
        _ => unreachable!(),
    };
    Ok(Bound {
        label: name.into(),
        ty: if property == Property::Center {
            Type::Scalar(Kind::Point)
        } else {
            Type::Float8
        },
        kind: bind::Kind::GeometryProperty(property, Box::new(bind::coerce(arg, target)?)),
    })
}

fn dimension([lo, hi]: polygon::Rect, i: usize) -> Result<Float8> {
    Float8::new(hi[i]).subtract(Float8::new(lo[i]))
}
fn box_area(rect: polygon::Rect) -> Result<Float8> {
    let w = dimension(rect, 0)?.get();
    let h = dimension(rect, 1)?.get();
    crate::sql::product::check(w, h, w * h)?;
    Ok(Float8::new(w * h))
}

pub(in crate::sql) fn property(op: Property, arg: Value) -> Result<Value> {
    if matches!(
        op,
        Property::ToPolygon | Property::ToPath | Property::PolygonBox | Property::PathLength
    ) || (op == Property::Area && matches!(arg, Value::Scalar(Kind::Path, _)))
    {
        return path::property(op, arg);
    }
    if matches!(op, Property::ToCircle | Property::InscribedBox) {
        return circle::convert(arg);
    }
    if let Property::Circle(f) = op {
        return circle::property(f, arg);
    }
    if arg == Value::Null {
        return Ok(Value::Null);
    }
    if let Value::Scalar(Kind::Line, text) = &arg {
        let [a, b, _] = reader(text, "line").line()?;
        return Ok(Value::Bool(projection::zero(
            if op == Property::LineHorizontal { a } else { b },
        )));
    }
    if let Value::Scalar(Kind::Polygon | Kind::Path, text) = &arg {
        if op == Property::PointCount {
            return Ok(Value::Integer(
                text.bytes().filter(|b| *b == b',').count().div_ceil(2) as i64,
            ));
        }
        if op == Property::Center {
            return Ok(Value::Scalar(
                Kind::Point,
                point(polygon::to_circle(text)?.0),
            ));
        }
    }
    if let Value::Scalar(Kind::Lseg, text) = &arg {
        return segment::property(op, text);
    }
    if let (Property::Diagonal, Value::Scalar(Kind::Box, text)) = (op, &arg) {
        return segment::property(op, text);
    }
    let rect = polygon::bounds(&arg)?;
    Ok(Value::Float8(match op {
        Property::Area => box_area(rect)?,
        Property::Width => dimension(rect, 0)?,
        Property::Height => dimension(rect, 1)?,
        Property::Center => {
            let mean = |i: usize| {
                Float8::new(rect[1][i])
                    .subtract(Float8::new(-rect[0][i]))
                    .map(|v| Float8::new(v.get() / 2.))
            };
            return Ok(Value::Scalar(Kind::Point, point([mean(0)?, mean(1)?])));
        }
        _ => unreachable!(),
    }))
}

pub(in crate::sql) fn box_compare(op: &str, a: Value, b: Value) -> Result<Value> {
    if a == Value::Null || b == Value::Null {
        return Ok(Value::Null);
    }
    let (x, y) = (
        box_area(polygon::bounds(&a)?)?.get(),
        box_area(polygon::bounds(&b)?)?.get(),
    );
    Ok(Value::Bool(match op {
        "=" => close(x, y),
        "<" => x + EPSILON < y,
        ">" => x > y + EPSILON,
        "<=" => x <= y + EPSILON,
        ">=" => x + EPSILON >= y,
        _ => unreachable!(),
    }))
}

pub(in crate::sql) fn point_value(coords: [f64; 2]) -> Value {
    Value::Scalar(Kind::Point, point(coords.map(Float8::new)))
}

pub(in crate::sql) fn box_value([lo, hi]: polygon::Rect) -> Value {
    Value::Scalar(
        Kind::Box,
        format!(
            "{},{}",
            point(hi.map(Float8::new)),
            point(lo.map(Float8::new))
        ),
    )
}

pub(super) fn path_inter(a: Value, b: Value) -> Result<Value> {
    let (Value::Scalar(Kind::Path, a), Value::Scalar(Kind::Path, b)) = (a, b) else {
        return Ok(Value::Null);
    };
    fn edges(text: &str) -> Result<Vec<[f64; 2]>> {
        let count = text.bytes().filter(|b| *b == b',').count().div_ceil(2);
        let (open, points) = reader(text, "path").path(count, true)?;
        let mut points = points
            .into_iter()
            .map(|p| p.map(|x| x.get()))
            .collect::<Vec<_>>();
        if !open && !points.is_empty() {
            points.push(points[0])
        }
        Ok(points)
    }
    let (a, b) = (edges(&a)?, edges(&b)?);
    if a.len() * b.len() > 1_000_000 {
        return Err(SqlError::new("54000", "path comparison limit exceeded"));
    }
    Ok(Value::Bool(a.windows(2).any(|p| {
        b.windows(2)
            .any(|q| polygon::intersection(p[0], p[1], q[0], q[1]).is_some())
    })))
}

// Internal geometric scalars use lossless coordinates. Round each canonical
// coordinate only at the text boundary, including exponent and special values.
pub(super) fn render(text: &str, digits: i8) -> String {
    let mut output = String::with_capacity(text.len());
    let delimiter = |c: char| matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | '{' | '}' | ',');
    for part in text.split_inclusive(delimiter) {
        let (number, suffix) = part.split_at(part.trim_end_matches(delimiter).len());
        if !number.is_empty() {
            let Ok(value) = number.parse::<f64>() else {
                return text.to_owned();
            };
            output.push_str(&float8::render(Float8::new(value), digits));
        }
        output.push_str(suffix);
    }
    output
}
