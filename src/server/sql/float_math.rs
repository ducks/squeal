use super::{
    bind::{self, Bound, Kind},
    float8::Float8,
    types::*,
};

#[link(name = "m")]
unsafe extern "C" {
    fn erf(x: f64) -> f64;
    fn erfc(x: f64) -> f64;
    fn tgamma(x: f64) -> f64;
    fn lgamma_r(x: f64, sign: *mut libc::c_int) -> f64;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Power,
    Round,
    Ceil,
    Sign,
    Sqrt,
    Cbrt,
    Trunc,
    Exp,
    Ln,
    Log,
    Log10,
    Sinh,
    Cosh,
    Tanh,
    Asinh,
    Acosh,
    Atanh,
    Erf,
    Erfc,
    Gamma,
    Lgamma,
    SinD,
    CosD,
    TanD,
    CotD,
    AsinD,
    AcosD,
    AtanD,
    Atan2D,
    Send,
}
use Op::*;
pub(super) fn named(name: &str) -> Option<Op> {
    Some(match name {
        "power" | "pow" => Power,
        "round" => Round,
        "ceil" | "ceiling" => Ceil,
        "sign" => Sign,
        "sqrt" | "|/" => Sqrt,
        "cbrt" | "||/" => Cbrt,
        "exp" => Exp,
        "ln" => Ln,
        "log" => Log,
        "log10" => Log10,
        "sinh" => Sinh,
        "cosh" => Cosh,
        "tanh" => Tanh,
        "asinh" => Asinh,
        "acosh" => Acosh,
        "atanh" => Atanh,
        "erf" => Erf,
        "erfc" => Erfc,
        "gamma" => Gamma,
        "lgamma" => Lgamma,
        "sind" => SinD,
        "cosd" => CosD,
        "tand" => TanD,
        "cotd" => CotD,
        "asind" => AsinD,
        "acosd" => AcosD,
        "atand" => AtanD,
        "atan2d" => Atan2D,
        "float8send" => Send,
        _ => return None,
    })
}

pub(super) fn bind_call(name: &str, op: Op, args: Vec<Bound>) -> Result<Bound> {
    if matches!(op, Exp | Ln | Log | Log10) {
        let invalid = || SqlError::new("42883", format!("unsupported function signature: {name}"));
        if !(args.len() == 1 || (name == "log" && args.len() == 2)) {
            return Err(invalid());
        }
        // For one argument, an integer or unknown literal prefers float8.
        // The two-argument signature exists only for numeric.
        let decimal = args.len() == 2 || args[0].ty.is_numeric();
        let ty = if decimal { Type::Numeric } else { Type::Float8 };
        let args = args
            .into_iter()
            .map(|a| match a.ty.numeric_base() {
                Type::Int2 | Type::Int4 | Type::Int8 | Type::Numeric | Type::Unknown => {
                    bind::coerce(a, ty)
                }
                Type::Float4 | Type::Float8 if !decimal => bind::coerce(a, ty),
                _ => Err(invalid()),
            })
            .collect::<Result<_>>()?;
        return Ok(Bound {
            kind: Kind::FloatMath(op, args),
            ty,
            label: name.into(),
        });
    }
    if op == Power
        && args.len() == 2
        && super::product::result_type(args[0].ty, args[1].ty) == Some(Type::Numeric)
    {
        let mut args = args.into_iter().map(|arg| bind::coerce(arg, Type::Numeric));
        return Ok(Bound {
            kind: Kind::Binary(
                "^".into(),
                Box::new(args.next().unwrap()?),
                Box::new(args.next().unwrap()?),
            ),
            ty: Type::Numeric,
            label: name.into(),
        });
    }
    let arity = if matches!(op, Power | Atan2D) { 2 } else { 1 };
    if args.len() != arity
        || matches!(op, Power | Round | Ceil | Sign | Sqrt)
            && args.iter().any(|a| a.ty == Type::Numeric)
            && !args
                .iter()
                .any(|a| matches!(a.ty, Type::Float4 | Type::Float8))
    {
        return Err(SqlError::new(
            "42883",
            format!("unsupported function signature: {name}"),
        ));
    }
    let args = args
        .into_iter()
        .map(|a| bind::coerce(a, Type::Float8))
        .collect::<Result<_>>()?;
    Ok(Bound {
        kind: Kind::FloatMath(op, args),
        ty: if matches!(op, Send) {
            Type::Bytea
        } else {
            Type::Float8
        },
        label: if matches!(name, "|/" | "||/") {
            "?column?"
        } else {
            name
        }
        .into(),
    })
}

fn range() -> SqlError {
    SqlError::new("22003", "input is out of range")
}
fn overflow() -> SqlError {
    SqlError::new("22003", "value out of range: overflow")
}
fn underflow() -> SqlError {
    SqlError::new("22003", "value out of range: underflow")
}

fn degrees(op: Op, x: f64) -> Result<f64> {
    if x.is_infinite() {
        return Err(range());
    }
    let mut d = x.abs() % 360.;
    let mut sin_sign = if x < 0. { -1. } else { 1. };
    let mut cos_sign = 1.;
    if d > 180. {
        d = 360. - d;
        sin_sign = -sin_sign;
    }
    if d > 90. {
        d = 180. - d;
        cos_sign = -cos_sign;
    }
    // Reduce to a quadrant before evaluating, keeping the signs of zero
    // until division so the poles of tangent and cotangent have the right sign.
    let sin = |a: f64| if a == 30. { 0.5 } else { a.to_radians().sin() };
    let s = sin(d) * sin_sign;
    let c = sin(90. - d) * cos_sign;
    Ok(match op {
        SinD => s,
        CosD => c,
        TanD => s / c,
        CotD => c / s,
        _ => unreachable!(),
    } + 0.)
}

// PostgreSQL folds constant SQL wrapper calls before inlining. A call
// over a column instead runs as the inlined two-argument logarithm.
fn constant_argument(arg: &Bound) -> bool {
    match &arg.kind {
        Kind::Literal(_) => true,
        Kind::Cast(x, _) | Kind::UnaryMinus(x) | Kind::UnaryPlus(x) => constant_argument(x),
        Kind::Binary(_, a, b) => constant_argument(a) && constant_argument(b),
        _ => false,
    }
}

pub(super) fn evaluate(
    op: Op,
    args: &[Bound],
    row: &[Value],
    params: &[Value],
    ctx: EvaluationContext,
) -> Result<Value> {
    if matches!(op, Exp | Ln | Log | Log10) && args[0].ty.is_numeric() {
        let values = args
            .iter()
            .map(|a| bind::evaluate(a, row, params, ctx))
            .collect::<Result<Vec<_>>>()?;
        if values.contains(&Value::Null) {
            return Ok(Value::Null);
        }
        let result = match values.as_slice() {
            [Value::Numeric(x)] if op == Exp => x.exponential()?,
            [Value::Numeric(x)] if op == Ln => x.logarithm(None)?,
            [Value::Numeric(x)] => {
                let name = if op == Log10 { "log10" } else { "log" };
                x.logarithm(Some(&super::numeric::input("10")?))
                    .map_err(|mut e| {
                        if constant_argument(&args[0]) {
                            e.context = Some(format!("SQL function \"{name}\" statement 1").into());
                        }
                        e
                    })?
            }
            [Value::Numeric(base), Value::Numeric(x)] => x.logarithm(Some(base))?,
            _ => {
                return Err(SqlError::new("XX000", "invalid numeric math arguments"));
            }
        };
        return Ok(Value::Numeric(result));
    }
    let mut v = [0.; 2];
    for (slot, arg) in v.iter_mut().zip(args) {
        match bind::evaluate(arg, row, params, ctx)? {
            Value::Float8(f) => *slot = f.get(),
            Value::Null => return Ok(Value::Null),
            _ => return Err(SqlError::new("XX000", "invalid double precision operand")),
        }
    }
    let [x, y] = v;
    let f = match op {
        Send => return Ok(Value::Bytes(x.to_be_bytes().to_vec())),
        Power => Float8::new(x).power(Float8::new(y))?.get(),
        Round => x.round_ties_even(),
        Ceil => x.ceil(),
        Sign => {
            if x > 0. {
                1.
            } else if x < 0. {
                -1.
            } else {
                0.
            }
        }
        Sqrt if x < 0. => {
            return Err(SqlError::new(
                "2201F",
                "cannot take square root of a negative number",
            ));
        }
        Sqrt => x.sqrt(),
        Cbrt => x.cbrt(),
        Trunc => x.trunc(),
        Ln | Log | Log10 if x == 0. => {
            return Err(SqlError::new("2201E", "cannot take logarithm of zero"));
        }
        Ln | Log | Log10 if x < 0. => {
            return Err(SqlError::new(
                "2201E",
                "cannot take logarithm of a negative number",
            ));
        }
        Ln => x.ln(),
        Log | Log10 => x.log10(),
        Exp => x.exp(),
        Sinh => x.sinh(),
        Cosh => x.cosh(),
        Tanh => x.tanh(),
        Asinh => x.asinh(),
        Acosh if x < 1. => return Err(range()),
        Acosh => x.acosh(),
        Atanh if x.abs() > 1. => return Err(range()),
        Atanh => x.atanh(),
        // Scalar libm calls have no pointer inputs except the writable sign
        // output of lgamma_r. The reentrant API avoids the global signgam.
        Erf => unsafe { erf(x) },
        Erfc => unsafe { erfc(x) },
        Gamma | Lgamma if x <= 0. && x.trunc() == x && (x.is_finite() || matches!(op, Gamma)) => {
            return Err(overflow());
        }
        Gamma => unsafe { tgamma(x) },
        Lgamma => unsafe { lgamma_r(x, &mut 0) },
        SinD | CosD | TanD | CotD => degrees(op, x)?,
        AsinD | AcosD if x.abs() > 1. => return Err(range()),
        AsinD if x.abs() == 0.5 => 30f64.copysign(x),
        AcosD if x.abs() == 0.5 => 90. - 30f64.copysign(x),
        AsinD => x.asin().to_degrees(),
        AcosD => x.acos().to_degrees(),
        AtanD => x.atan().to_degrees(),
        Atan2D => x.atan2(y).to_degrees(),
    };
    if x.is_finite() && matches!(op, Exp | Gamma | Lgamma) {
        if f.is_infinite() {
            return Err(overflow());
        }
        if f == 0. && !matches!(op, Lgamma) {
            return Err(underflow());
        }
    }
    Ok(Value::Float8(Float8::new(f)))
}
