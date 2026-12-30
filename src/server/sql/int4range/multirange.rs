use super::*;
use crate::sql::bind::{self, Bound};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Construct,
    Contains,
    Contained,
    Overlap,
    Before,
    After,
    OverLeft,
    OverRight,
    Adjacent,
}

pub fn constructor(mut args: Vec<Bound>) -> Result<Bound> {
    if args.len() == 1
        && matches!(
            args[0].ty,
            Type::Unknown | Type::Text | Type::Int4MultiRange
        )
    {
        let mut cast = bind::coerce_mode(args.pop().unwrap(), Type::Int4MultiRange, true)?;
        cast.label = "int4multirange".into();
        return Ok(cast);
    }
    let args = args
        .into_iter()
        .map(|arg| {
            if !matches!(arg.ty, Type::Int4Range | Type::Unknown) {
                return Err(SqlError::new(
                    "42883",
                    "unsupported function signature: int4multirange",
                ));
            }
            bind::coerce(arg, Type::Int4Range)
        })
        .collect::<Result<_>>()?;
    Ok(Bound {
        ty: Type::Int4MultiRange,
        label: "int4multirange".into(),
        kind: bind::Kind::MultiRange(Op::Construct, args),
    })
}

pub fn predicate(symbol: &str) -> Option<Op> {
    Some(match symbol {
        "@>" => Op::Contains,
        "<@" => Op::Contained,
        "&&" => Op::Overlap,
        "<<" => Op::Before,
        ">>" => Op::After,
        "&<" => Op::OverLeft,
        "&>" => Op::OverRight,
        "-|-" => Op::Adjacent,
        _ => return None,
    })
}

impl Op {
    pub fn bind(self, a: Bound, b: Bound) -> Result<Bound> {
        use Type::{Int4MultiRange as Multi, Int4Range as Single};
        let a = if a.ty == Type::Unknown {
            bind::coerce(a, Multi)?
        } else {
            a
        };
        let b = if b.ty == Type::Unknown {
            bind::coerce(b, Multi)?
        } else {
            b
        };
        if !matches!(
            (a.ty.domain_base(), b.ty.domain_base()),
            (Multi, Multi | Single) | (Single, Multi)
        ) && !matches!(
            (self, a.ty.domain_base(), b.ty.domain_base()),
            (Self::Contains, Multi, Type::Int4) | (Self::Contained, Type::Int4, Multi)
        ) {
            return Err(SqlError::new("42883", "incompatible multirange operands"));
        }
        Ok(Bound {
            ty: Type::Bool,
            label: "?column?".into(),
            kind: bind::Kind::MultiRange(self, vec![a, b]),
        })
    }

    pub fn evaluate(self, args: &[Value]) -> Result<Value> {
        if matches!(self, Self::Construct) {
            if matches!(args, [Value::Null]) {
                return Ok(Value::Null);
            }
            let mut parts = Vec::new();
            for arg in args {
                match arg {
                    Value::Int4Range(r) => parts.push(*r),
                    Value::Null => {
                        return Err(SqlError::new(
                            "22004",
                            "multirange values cannot contain null members",
                        ));
                    }
                    _ => return Err(SqlError::new("XX000", "invalid multirange member")),
                }
            }
            return Ok(Value::Int4MultiRange(Int4MultiRange::new(parts)?));
        }
        if args.contains(&Value::Null) {
            return Ok(Value::Null);
        }
        if let [Value::Int4MultiRange(m), Value::Integer(n)]
        | [Value::Integer(n), Value::Int4MultiRange(m)] = args
        {
            return Ok(Value::Bool(m.parts().iter().any(|part| {
                let (lo, hi) = part.endpoints().expect("nonempty multirange component");
                lo.is_none_or(|x| i64::from(x) <= *n) && hi.is_none_or(|x| *n < i64::from(x))
            })));
        }
        fn components(value: &Value) -> Result<&[Int4Range]> {
            match value {
                Value::Int4MultiRange(m) => Ok(m.parts()),
                Value::Int4Range(Int4Range(None)) => Ok(&[]),
                Value::Int4Range(r) => Ok(std::slice::from_ref(r)),
                _ => Err(SqlError::new("XX000", "invalid multirange operand")),
            }
        }
        Ok(Value::Bool(
            self.compare(components(&args[0])?, components(&args[1])?),
        ))
    }

    fn compare(self, a: &[Int4Range], b: &[Int4Range]) -> bool {
        let (Some(x), Some(y)) = (span(a), span(b)) else {
            return match self {
                Self::Contains => b.is_empty(),
                Self::Contained => a.is_empty(),
                _ => false,
            };
        };
        match self {
            Self::Contains => contains(a, b),
            Self::Contained => contains(b, a),
            Self::Overlap => overlaps(a, b),
            Self::Before => before(x, y),
            Self::After => before(y, x),
            Self::OverLeft => upper(x) <= upper(y),
            Self::OverRight => x.0 >= y.0,
            Self::Adjacent => {
                matches!((x.1, y.0), (Some(i), Some(j)) if i == j)
                    || matches!((y.1, x.0), (Some(i), Some(j)) if i == j)
            }
            Self::Construct => unreachable!(),
        }
    }
}

impl Int4MultiRange {
    pub(in crate::sql) fn merge(&self) -> Int4Range {
        Int4Range(span(self.parts()))
    }
}

type Interval = (Option<i32>, Option<i32>);

// Positional operators consider only the outside edges, even across gaps.
fn span(parts: &[Int4Range]) -> Option<Interval> {
    Some((parts.first()?.0?.0, parts.last()?.0?.1))
}

fn upper(x: Interval) -> (bool, Option<i32>) {
    (x.1.is_none(), x.1)
}

fn before(x: Interval, y: Interval) -> bool {
    matches!((x.1, y.0), (Some(i), Some(j)) if i <= j)
}

// Normalization guarantees sorted, nonempty and nonadjacent components.
fn contains(mut a: &[Int4Range], b: &[Int4Range]) -> bool {
    for part in b {
        let y = part.0.unwrap();
        while a.first().is_some_and(|r| before(r.0.unwrap(), y)) {
            a = &a[1..];
        }
        let Some(x) = a.first().and_then(|r| r.0) else {
            return false;
        };
        if x.0 > y.0 || upper(x) < upper(y) {
            return false;
        }
    }
    true
}

fn overlaps(mut a: &[Int4Range], mut b: &[Int4Range]) -> bool {
    while let (Some(x), Some(y)) = (a.first(), b.first()) {
        let (x, y) = (x.0.unwrap(), y.0.unwrap());
        if before(x, y) {
            a = &a[1..];
        } else if before(y, x) {
            b = &b[1..];
        } else {
            return true;
        }
    }
    false
}
