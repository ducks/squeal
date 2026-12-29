use super::*;
use crate::sql::{
    bind::{self, Bound, Kind},
    float_math,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Gcd,
    Lcm,
    Factorial,
    PgLsn,
    Sqrt,
    Round,
    Trunc,
    Ceil,
    Floor,
    Sign,
    Increment,
    Scale,
    MinScale,
    TrimScale,
    Div,
    Mod,
}

use Op::*;

impl Op {
    pub fn named(name: &str, arity: usize) -> Option<Self> {
        Some(match name {
            "factorial" => Factorial,
            "pg_lsn" => PgLsn,
            "round" => Round,
            "sqrt" => Sqrt,
            "trunc" if arity == 2 => Trunc,
            "ceil" | "ceiling" => Ceil,
            "sign" => Sign,
            "numeric_inc" => Increment,
            "scale" => Scale,
            "min_scale" => MinScale,
            "trim_scale" => TrimScale,
            "div" => Div,
            "mod" => Mod,
            _ => return None,
        })
    }

    pub fn bind(self, name: &str, args: Vec<Bound>) -> Result<Bound> {
        let invalid = || SqlError::new("42883", format!("unsupported function signature: {name}"));
        if args.len() == 1 && !args[0].ty.is_numeric() && matches!(self, Round | Ceil | Sign | Sqrt)
        {
            return float_math::bind_call(name, float_math::named(name).unwrap(), args);
        }
        let arity = match self {
            Round | Trunc => 1..=2,
            Div | Mod | Gcd | Lcm => 2..=2,
            _ => 1..=1,
        };
        if !arity.contains(&args.len()) {
            return Err(invalid());
        }
        // A type-name call with a string literal resolves as a cast before
        // the numeric overload. A parameter still needs numeric inference.
        if self == PgLsn
            && (matches!(args[0].ty, Type::Text | Type::PgLsn)
                || (args[0].ty == Type::Unknown && matches!(args[0].kind, Kind::Literal(_))))
        {
            let mut result =
                bind::coerce_mode(args.into_iter().next().unwrap(), Type::PgLsn, true)?;
            result.label = name.into();
            return Ok(result);
        }
        if self == Mod
            && args
                .iter()
                .any(|a| matches!(a.ty, Type::Int2 | Type::Int4 | Type::Int8))
            && args
                .iter()
                .all(|a| matches!(a.ty, Type::Unknown | Type::Int2 | Type::Int4 | Type::Int8))
        {
            let mut args = args.into_iter();
            let mut result = bind::arithmetic(
                "%",
                args.next().unwrap(),
                args.next().unwrap(),
                0,
                Default::default(),
            )?;
            result.label = name.into();
            return Ok(result);
        }
        let args = args
            .into_iter()
            .enumerate()
            .map(|(i, arg)| {
                let ty = if self == Factorial {
                    if !matches!(
                        arg.ty.domain_base(),
                        Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown
                    ) {
                        return Err(invalid());
                    }
                    Type::Int8
                } else if i == 1 && matches!(self, Round | Trunc) {
                    if !matches!(arg.ty, Type::Int2 | Type::Int4 | Type::Unknown) {
                        return Err(invalid());
                    }
                    Type::Int4
                } else {
                    if !matches!(
                        arg.ty.numeric_base(),
                        Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown | Type::Numeric
                    ) {
                        return Err(invalid());
                    }
                    Type::Numeric
                };
                bind::coerce(arg, ty)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Bound {
            kind: Kind::NumericCall(self, args),
            ty: if self == PgLsn {
                Type::PgLsn
            } else if matches!(self, Scale | MinScale) {
                Type::Int4
            } else {
                Type::Numeric
            },
            label: name.into(),
        })
    }

    pub fn evaluate(self, args: Vec<Value>) -> Result<Value> {
        if args.contains(&Value::Null) {
            return Ok(Value::Null);
        }
        let mut args = args.into_iter();
        if self == Factorial {
            let Some(Value::Integer(n)) = args.next() else {
                return Err(SqlError::new("XX000", "invalid factorial argument"));
            };
            return Numeric::factorial(n).map(Value::Numeric);
        }
        let Some(Value::Numeric(mut x)) = args.next() else {
            return Err(SqlError::new("XX000", "invalid numeric argument"));
        };
        if self == PgLsn {
            if x.is_nan() {
                return Err(SqlError::new("0A000", "cannot convert NaN to pg_lsn"));
            }
            return x.adjust_lsn(0, false).map(Value::PgLsn);
        }
        if matches!(self, Div | Mod | Gcd | Lcm) {
            let Some(Value::Numeric(y)) = args.next() else {
                return Err(SqlError::new("XX000", "invalid numeric divisor"));
            };
            if matches!(self, Gcd | Lcm) {
                return x.gcd_lcm(&y, self == Lcm).map(Value::Numeric);
            }
            let mode = if self == Div {
                Division::Integral
            } else {
                Division::Remainder
            };
            return Ok(Value::Numeric(x.divide(&y, mode)?));
        }
        if self == Sqrt {
            return Ok(Value::Numeric(x.square_root()?));
        }
        if self == Sign && !x.is_nan() {
            return Ok(Value::Numeric(input(if x.zero() {
                "0"
            } else if x.negative() {
                "-1"
            } else {
                "1"
            })?));
        }
        let Finite(n) = &mut x.0 else {
            return Ok(if matches!(self, Scale | MinScale) {
                Value::Null
            } else {
                Value::Numeric(x)
            });
        };
        let significant_scale = (n.digits.len() as i32 - n.point).max(0) as u16;
        match self {
            Scale => return Ok(Value::Integer(n.scale.into())),
            MinScale => return Ok(Value::Integer(significant_scale.into())),
            TrimScale => n.scale = significant_scale,
            Increment => x = x.combine(input("1")?, false)?,
            Round | Trunc => {
                let scale = match args.next() {
                    Some(Value::Integer(scale)) => scale,
                    None => 0,
                    _ => return Err(SqlError::new("XX000", "invalid numeric scale")),
                };
                // Any negative scale past the largest possible whole part
                // produces zero. Positive scales must fit the rendered limit.
                if scale > MAX_DECIMAL as i64 {
                    return Err(SqlError::new("54000", "numeric result limit exceeded"));
                }
                x.rescale(scale.max(-(MAX_DECIMAL as i64) - 1) as i16, self == Round);
            }
            Ceil | Floor => {
                let adjust = significant_scale > 0 && n.negative == (self == Floor);
                x.rescale(0, false);
                if adjust {
                    x = x.combine(input("1")?, self == Floor)?;
                }
            }
            Sign | Div | Mod | Sqrt | Gcd | Lcm | Factorial | PgLsn => unreachable!(),
        }
        if !x.valid() {
            return Err(SqlError::new("54000", "numeric result limit exceeded"));
        }
        Ok(Value::Numeric(x))
    }
}
