use super::address_money::{cents, render};
use super::bind::{Bound, Kind, coerce_with_context};
use super::discovery::Kind::Money;
use super::functions::Function;
use super::types::*;
use super::{float8::Float8, numeric};

pub(super) const TYPE: Type = Type::Scalar(Money);

fn cash(amount: i64) -> Value {
    Value::Scalar(Money, render(amount))
}

pub(super) fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    // Canonical values have exactly two fractional digits and grouped thousands.
    match (a.starts_with('-'), b.starts_with('-')) {
        (true, true) => (b.len(), b).cmp(&(a.len(), a)),
        (false, false) => (a.len(), a).cmp(&(b.len(), b)),
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
    }
}

pub(super) fn has_cast(source: Type, target: Type) -> bool {
    matches!(
        (source.string_cast_type(), target.string_cast_type()),
        (TYPE, Type::Numeric) | (Type::Int4 | Type::Int8 | Type::Numeric, TYPE)
    )
}

pub(super) fn cast(value: Value, target: Type) -> Result<Value> {
    match value {
        Value::Null => Ok(Value::Null),
        Value::Scalar(Money, s) => Ok(Value::Numeric(
            numeric::input(&s.replace(['$', ','], ""))?.apply(target)?,
        )),
        Value::Integer(n) => {
            Ok(cash(n.checked_mul(100).ok_or_else(|| {
                SqlError::new("22003", "bigint out of range")
            })?))
        }
        Value::Numeric(n) => Ok(cash(
            n.multiply(&numeric::input("100")?)?.integer(Type::Int8)?,
        )),
        _ => Err(SqlError::new("XX000", "invalid money conversion")),
    }
}

pub(super) fn bind_function(
    function: Function,
    name: &str,
    inputs: Vec<Bound>,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let words = function == Function::CashWords;
    if inputs.len() != if words { 1 } else { 2 }
        || inputs.iter().any(|a| !matches!(a.ty, TYPE | Type::Unknown))
    {
        return Err(SqlError::new("42883", format!("invalid arguments for {name}")).at(position));
    }
    let inputs = inputs
        .into_iter()
        .map(|a| coerce_with_context(a, TYPE, context))
        .collect::<Result<_>>()?;
    Ok(Bound {
        kind: Kind::Cash(function, inputs),
        ty: if words { Type::Text } else { TYPE },
        label: name.into(),
    })
}

pub(super) fn function(function: Function, values: &[Value]) -> Result<Value> {
    if values.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    match (function, values) {
        (Function::CashWords, [Value::Scalar(Money, s)]) => Ok(Value::Text(words(cents(s)?))),
        (Function::CashLarger | Function::CashSmaller, [a, b]) => {
            let greater = super::order::compare(a, b).is_gt();
            Ok(if greater == (function == Function::CashLarger) {
                a.clone()
            } else {
                b.clone()
            })
        }
        _ => Err(SqlError::new("XX000", "invalid money function operands")),
    }
}

pub(super) fn bind_binary(
    op: &str,
    mut a: Bound,
    mut b: Bound,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let factor = |ty| {
        matches!(
            ty,
            Type::Int2 | Type::Int4 | Type::Int8 | Type::Float4 | Type::Float8
        )
    };
    let ty = match (op, a.ty, b.ty) {
        ("+" | "-" | "/", TYPE | Type::Unknown, TYPE | Type::Unknown) => {
            a = coerce_with_context(a, TYPE, context)?;
            b = coerce_with_context(b, TYPE, context)?;
            if op == "/" { Type::Float8 } else { TYPE }
        }
        ("*" | "/", TYPE, t) | ("*", t, TYPE) if factor(t) => TYPE,
        ("*" | "/", TYPE, t) if t.is_numeric() || t == Type::Unknown => {
            b = coerce_with_context(b, Type::Float8, context)?;
            TYPE
        }
        ("*", t, TYPE) if t.is_numeric() || t == Type::Unknown => {
            a = coerce_with_context(a, Type::Float8, context)?;
            TYPE
        }
        _ => {
            let message = format!(
                "operator does not exist: {} {op} {}",
                a.ty.display_name(),
                b.ty.display_name()
            );
            return Err(SqlError::new("42883", message).at(position)
                .hint("No operator matches the given name and argument types. You might need to add explicit type casts."));
        }
    };
    Ok(Bound {
        kind: Kind::Binary(op.into(), Box::new(a), Box::new(b)),
        ty,
        label: "?column?".into(),
    })
}

fn range() -> SqlError {
    SqlError::new("22003", "money out of range")
}
fn zero() -> SqlError {
    SqlError::new("22012", "division by zero")
}

pub(super) fn binary(op: &str, a: Value, b: Value) -> Result<Value> {
    let (amount, factor) = match (a, b) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (Value::Scalar(Money, s), other) | (other, Value::Scalar(Money, s)) => (cents(&s)?, other),
        _ => return Err(SqlError::new("XX000", "invalid money operands")),
    };
    let n = match (op, factor) {
        ("+", Value::Scalar(Money, s)) => amount.checked_add(cents(&s)?),
        ("-", Value::Scalar(Money, s)) => amount.checked_sub(cents(&s)?),
        ("/", Value::Scalar(Money, s)) => {
            let divisor = cents(&s)?;
            if divisor == 0 {
                return Err(zero());
            }
            return Ok(Value::Float8(Float8::new(amount as f64 / divisor as f64)));
        }
        ("*", Value::Integer(i)) => amount.checked_mul(i),
        ("/", Value::Integer(0)) => return Err(zero()),
        ("/", Value::Integer(i)) => amount.checked_div(i),
        (_, Value::Float8(f)) => Some(scale(amount, f.get(), op)?),
        (_, Value::Float4(f)) => Some(scale(amount, f64::from(f.get()), op)?),
        _ => return Err(SqlError::new("XX000", "invalid money operands")),
    };
    Ok(cash(n.ok_or_else(range)?))
}

fn scale(amount: i64, f: f64, op: &str) -> Result<i64> {
    if op == "/" && f == 0.0 {
        return Err(zero());
    }
    let result = if op == "/" {
        amount as f64 / f
    } else {
        amount as f64 * f
    };
    if f.is_finite() && result.is_infinite() {
        return Err(SqlError::new("22003", "value out of range: overflow"));
    }
    let rounded = result.round_ties_even();
    if !(i64::MIN as f64..-(i64::MIN as f64)).contains(&rounded) {
        return Err(range());
    }
    Ok(rounded as i64)
}

fn group(n: usize) -> String {
    const SMALL: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    match n {
        0..20 => SMALL[n].into(),
        20..100 if n % 10 == 0 => TENS[n / 10].into(),
        20..100 => format!("{} {}", TENS[n / 10], SMALL[n % 10]),
        _ if n % 100 == 0 => format!("{} hundred", SMALL[n / 100]),
        _ => format!(
            "{} hundred {}{}",
            SMALL[n / 100],
            if n % 100 < 20 { "and " } else { "" },
            group(n % 100)
        ),
    }
}

fn words(amount: i64) -> String {
    let absolute = amount.unsigned_abs();
    let dollars = absolute / 100;
    let cents = (absolute % 100) as usize;
    let mut text = String::from(if amount < 0 { "minus " } else { "" });
    let mut divisor = 1_000_000_000_000_000;
    for scale in ["quadrillion", "trillion", "billion", "million", "thousand"] {
        let section = (dollars / divisor) % 1000;
        if section != 0 {
            text.push_str(&format!("{} {scale} ", group(section as usize)));
        }
        divisor /= 1000;
    }
    if dollars == 0 || dollars % 1000 != 0 {
        text.push_str(&group((dollars % 1000) as usize));
    }
    text.push_str(if dollars == 1 {
        " dollar and "
    } else {
        " dollars and "
    });
    text.push_str(&group(cents));
    text.push_str(if cents == 1 { " cent" } else { " cents" });
    text[..1].make_ascii_uppercase();
    text
}
