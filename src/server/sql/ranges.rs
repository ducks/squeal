use super::types::*;
use std::cmp::Reverse;

#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
#[repr(i32)]
pub enum Kind {
    Numeric = 3906,
    Timestamp = 3908,
    Timestamptz = 3910,
    Date = 3912,
    Int8 = 3926,
}

pub const KINDS: [Kind; 5] = [
    Kind::Numeric,
    Kind::Timestamp,
    Kind::Timestamptz,
    Kind::Date,
    Kind::Int8,
];

// At equal values an inclusive lower bound sorts before an exclusive one.
// The unbounded upper endpoint sorts last.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Upper {
    Finite(Value, bool),
    Infinite,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Bounds {
    lower: Option<(Value, Reverse<bool>)>,
    upper: Upper,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "(Kind,String)", into = "(Kind,String)")]
pub struct Range {
    pub kind: Kind,
    bounds: Option<Bounds>,
}

impl TryFrom<(Kind, String)> for Range {
    type Error = String;
    fn try_from((kind, text): (Kind, String)) -> std::result::Result<Self, String> {
        let parsed = kind
            .parse(&text, Default::default())
            .map_err(|e| e.message)?;
        if parsed.output(Default::default()) != text {
            return Err("noncanonical stored range".into());
        }
        Ok(parsed)
    }
}

impl From<Range> for (Kind, String) {
    fn from(value: Range) -> Self {
        (value.kind, value.output(Default::default()))
    }
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Numeric => "numrange",
            Self::Timestamp => "tsrange",
            Self::Timestamptz => "tstzrange",
            Self::Date => "daterange",
            Self::Int8 => "int8range",
        }
    }
    pub fn subtype(self) -> Type {
        match self {
            Self::Numeric => Type::Numeric,
            Self::Timestamp => Type::Timestamp(None),
            Self::Timestamptz => Type::Timestamptz(None),
            Self::Date => Type::Date,
            Self::Int8 => Type::Int8,
        }
    }
    pub fn input(self, text: &str, context: EvaluationContext) -> Result<Value> {
        Ok(Value::Range(Box::new(self.parse(text, context)?)))
    }

    fn parse(self, text: &str, context: EvaluationContext) -> Result<Range> {
        let Some(bounds) = super::int4range::parse(text)? else {
            return Ok(Range {
                kind: self,
                bounds: None,
            });
        };
        let parse = |s| {
            cast_context(
                Value::Text(s),
                Type::Unknown,
                self.subtype(),
                false,
                context,
            )
        };
        self.canonical(
            bounds.lower.map(parse).transpose()?,
            bounds.upper.map(parse).transpose()?,
            bounds.lower_inclusive,
            bounds.upper_inclusive,
        )
    }

    fn canonical(
        self,
        mut lower: Option<Value>,
        mut upper: Option<Value>,
        mut li: bool,
        mut ui: bool,
    ) -> Result<Range> {
        let empty = Range {
            kind: self,
            bounds: None,
        };
        if let (Some(a), Some(b)) = (&lower, &upper) {
            if a > b {
                return Err(SqlError::new(
                    "22000",
                    "range lower bound must be less than or equal to range upper bound",
                ));
            }
            if a == b && !(li && ui) {
                return Ok(empty);
            }
        }
        // PostgreSQL canonicalizes discrete bounds to [lower, upper), except
        // for explicit date infinities which have no finite successor.
        for (bound, inclusive, want) in [(&mut lower, &mut li, true), (&mut upper, &mut ui, false)]
        {
            if *inclusive == want {
                continue;
            }
            match bound {
                Some(Value::Integer(n)) => {
                    *n = n
                        .checked_add(1)
                        .ok_or_else(|| SqlError::new("22003", "bigint out of range"))?
                }
                Some(Value::Date(d)) if !matches!(*d, i32::MIN | i32::MAX) => {
                    *d += 1;
                    if !super::date::valid(*d) {
                        return Err(SqlError::new("22008", "date out of range"));
                    }
                }
                _ => continue,
            }
            *inclusive = want;
        }
        if lower.is_some() && lower == upper && !(li && ui) {
            return Ok(empty);
        }
        Ok(Range {
            kind: self,
            bounds: Some(Bounds {
                lower: lower.map(|v| (v, Reverse(li))),
                upper: upper.map_or(Upper::Infinite, |v| Upper::Finite(v, ui)),
            }),
        })
    }

    pub fn decode(self, bytes: &[u8], decode: impl Fn(&[u8]) -> Result<Value>) -> Result<Value> {
        let short = || SqlError::new("08P01", "insufficient data left in message");
        let (&flags, mut data) = bytes.split_first().ok_or_else(short)?;
        let mut read = |flag: u8| -> Result<Option<Value>> {
            if flags & (1 | flag) != 0 {
                return Ok(None);
            }
            let (len, tail) = data.split_at_checked(4).ok_or_else(short)?;
            let len = u32::from_be_bytes(len.try_into().unwrap()) as usize;
            let (raw, tail) = tail.split_at_checked(len).ok_or_else(short)?;
            data = tail;
            Ok(Some(decode(raw)?))
        };
        let lower = read(8)?;
        let upper = read(16)?;
        if !data.is_empty() {
            return Err(SqlError::new("08P01", "invalid message format"));
        }
        let range = if flags & 1 != 0 {
            Range {
                kind: self,
                bounds: None,
            }
        } else {
            self.canonical(lower, upper, flags & 2 != 0, flags & 4 != 0)?
        };
        Ok(Value::Range(Box::new(range)))
    }
}

impl Bounds {
    fn endpoints(&self) -> (Option<&Value>, Option<&Value>, u8) {
        let (lower, lf) = match &self.lower {
            None => (None, 8),
            Some((v, Reverse(inc))) => (Some(v), if *inc { 2 } else { 0 }),
        };
        let (upper, uf) = match &self.upper {
            Upper::Infinite => (None, 16),
            Upper::Finite(v, inc) => (Some(v), if *inc { 4 } else { 0 }),
        };
        (lower, upper, lf | uf)
    }
}
impl Range {
    pub fn bytes(&self) -> usize {
        let mut bytes = std::mem::size_of::<Self>();
        if let Some(bounds) = &self.bounds {
            let (lo, hi, _) = bounds.endpoints();
            bytes += lo.into_iter().chain(hi).map(Value::bytes).sum::<usize>();
        }
        bytes
    }
    pub fn output(&self, context: EvaluationContext) -> String {
        let Some(bounds) = &self.bounds else {
            return "empty".into();
        };
        let (lo, hi, flags) = bounds.endpoints();
        let render = |v: Option<&Value>| {
            let s = v
                .and_then(|v| v.wire_with_context(context))
                .unwrap_or_default();
            if s.contains(char::is_whitespace) {
                format!("\"{s}\"")
            } else {
                s
            }
        };
        format!(
            "{}{},{}{}",
            if flags & 2 != 0 { '[' } else { '(' },
            render(lo),
            render(hi),
            if flags & 4 != 0 { ']' } else { ')' }
        )
    }
    pub fn binary(&self, encode: impl Fn(&Value) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
        let Some(bounds) = &self.bounds else {
            return Ok(vec![1]);
        };
        let (lo, hi, flags) = bounds.endpoints();
        let mut bytes = vec![flags];
        for value in lo.into_iter().chain(hi) {
            let raw = encode(value)?;
            bytes.extend_from_slice(&(raw.len() as u32).to_be_bytes());
            bytes.extend(raw);
        }
        Ok(bytes)
    }
}
