// Bounded geometric text I/O following PostgreSQL 18.7 geo_ops.c.
use super::discovery::Kind;
use super::float8::{self, Float8};
use super::types::*;

type Point = [Float8; 2];
const MAX_POINTS: usize = 10_000;
const EPSILON: f64 = 1.0e-6;

fn trim(text: &str) -> &str {
    text.trim_start_matches(|c| matches!(c, ' ' | '\t'..='\r'))
}

fn show(value: Float8) -> String {
    float8::render(value, EvaluationContext::default().extra_float_digits)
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

    fn circle(&mut self) -> Result<String> {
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
        Ok(format!("<{},{}>", point(center), show(radius)))
    }

    fn line(&mut self) -> Result<String> {
        let [a, b, c] = if self.eat('{') {
            let a = self.number()?;
            self.expect(',')?;
            let b = self.number()?;
            self.expect(',')?;
            let c = self.number()?;
            self.expect('}')?;
            if a.get().abs() <= EPSILON && b.get().abs() <= EPSILON {
                return Err(SqlError::new(
                    "22P02",
                    "invalid line specification: A and B cannot both be zero",
                ));
            }
            [a, b, c]
        } else {
            let (_, points) = self.path(2, true)?;
            line_through(points[0], points[1])?
        };
        Ok(format!("{{{},{},{}}}", show(a), show(b), show(c)))
    }
}

fn line_through(p: Point, q: Point) -> Result<[Float8; 3]> {
    let [x, y] = p.map(Float8::get);
    let [u, v] = q.map(Float8::get);
    let close = |a: f64, b: f64| a == b || (a - b).abs() <= EPSILON;
    // A NaN requires exact equality of both coordinates for duplicate points.
    let duplicate = if [x, y, u, v].iter().any(|n| n.is_nan()) {
        p == q
    } else {
        close(x, u) && close(y, v)
    };
    if duplicate {
        return Err(SqlError::new(
            "22P02",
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
        Kind::Circle => reader.circle()?,
        Kind::Line => reader.line()?,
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
