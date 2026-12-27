use super::{
    bind::{Bound, Kind, coerce},
    discovery::Kind::{self as Scalar, Macaddr, Macaddr8},
    functions::Function,
    types::*,
};
use std::fmt::Write;

fn render(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 3);
    for byte in bytes {
        if !text.is_empty() {
            text.push(':');
        }
        write!(text, "{byte:02x}").expect("string write");
    }
    text
}

pub(super) fn input8(original: &str) -> Result<String> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type macaddr8: \"{original}\""),
        )
    };
    let mut rest = original.trim_ascii_start();
    let mut separator = None;
    let mut bytes = [0u8; 8];
    let mut n = 0;
    // mac8.c consumes pairs of hex digits with optional consistent separators.
    while rest.len() >= 2 {
        let pair = rest.get(..2).ok_or_else(invalid)?;
        if n == 8 || !pair.bytes().all(|d| d.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        bytes[n] = u8::from_str_radix(pair, 16).map_err(|_| invalid())?;
        n += 1;
        rest = &rest[2..];
        if rest.starts_with([':', '.', '-']) {
            let ch = rest.as_bytes()[0];
            if separator.replace(ch).is_some_and(|prior| prior != ch) {
                return Err(invalid());
            }
            rest = &rest[1..];
        }
        if matches!(n, 6 | 8) && rest.as_bytes().first().is_some_and(u8::is_ascii_whitespace) {
            if !rest.trim_ascii().is_empty() {
                return Err(invalid());
            }
            break;
        }
    }
    if n == 6 {
        bytes.copy_within(3..6, 5);
        bytes[3..5].copy_from_slice(&[0xff, 0xfe]);
    } else if n != 8 {
        return Err(invalid());
    }
    Ok(render(&bytes))
}

pub(super) fn convert(text: &str, target: Scalar) -> Result<Value> {
    if target == Macaddr8 {
        return target.parse(text, -1);
    }
    if text.get(9..15) != Some("ff:fe:") {
        return Err(SqlError::new("22003", "macaddr8 data out of range to convert to macaddr")
         .hint("Only addresses that have FF and FE as values in the 4th and 5th bytes from the left, for example xx:xx:xx:ff:fe:xx:xx:xx, are eligible to be converted from macaddr8 to macaddr."));
    }
    Ok(Value::Scalar(
        target,
        format!("{}{}", &text[..9], &text[15..]),
    ))
}

pub(super) fn bind_unary(
    function: Option<Function>,
    arg: Bound,
    name: &str,
    position: usize,
) -> Result<Bound> {
    let (function, ty) = match (function, arg.ty) {
        (None, Type::Scalar(Macaddr)) => (Function::MacNot, arg.ty),
        (None, Type::Scalar(Macaddr8)) => (Function::Mac8Not, arg.ty),
        (Some(Function::MacTrunc), ty) if ty.is_mac() => (Function::MacTrunc, ty),
        (Some(f @ (Function::MacNot | Function::Mac8Not | Function::MacSet7)), ty)
            if ty.is_mac() || ty == Type::Unknown =>
        {
            (
                f,
                Type::Scalar(if f == Function::MacNot {
                    Macaddr
                } else {
                    Macaddr8
                }),
            )
        }
        _ => return Err(SqlError::new("0A000", "expected typed MAC address").at(position)),
    };
    Ok(Bound {
        kind: Kind::MacFunction(function, Box::new(coerce(arg, ty)?)),
        ty,
        label: name.into(),
    })
}

pub(super) fn bind_binary(op: &str, a: Bound, b: Bound, position: usize) -> Result<Bound> {
    let ty = match (a.ty, b.ty) {
        (x, Type::Unknown) | (Type::Unknown, x) => x,
        (x, y) if x == y => x,
        (x, y) if x.is_mac() && y.is_mac() => {
            return Err(SqlError::new("42725", "ambiguous MAC operator").at(position));
        }
        _ => return Err(SqlError::new("42883", "expected MAC addresses").at(position)),
    };
    Ok(Bound {
        kind: Kind::Binary(
            op.into(),
            Box::new(coerce(a, ty)?),
            Box::new(coerce(b, ty)?),
        ),
        ty,
        label: "?column?".into(),
    })
}

fn octets(text: &str) -> Result<Vec<u8>> {
    text.split(':')
        .map(|part| {
            u8::from_str_radix(part, 16)
                .map_err(|_| SqlError::new("XX000", "invalid stored MAC address"))
        })
        .collect()
}

pub(super) fn unary(function: Function, input: Value) -> Result<Value> {
    let (ty, text) = match input {
        Value::Null => return Ok(Value::Null),
        Value::Scalar(k, text) => (k, text),
        _ => return Err(SqlError::new("XX000", "invalid MAC operand")),
    };
    let mut bytes = octets(&text)?;
    match function {
        Function::MacNot | Function::Mac8Not => bytes.iter_mut().for_each(|b| *b = !*b),
        Function::MacSet7 => bytes[0] |= 2,
        Function::MacTrunc => bytes[3..].fill(0),
        _ => unreachable!(),
    }
    Ok(Value::Scalar(ty, render(&bytes)))
}

pub(super) fn binary(op: &str, a: Value, b: Value) -> Result<Value> {
    match (a, b) {
        (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
        (Value::Scalar(ty, a), Value::Scalar(_, b)) => {
            let mut bytes = octets(&a)?;
            for (x, y) in bytes.iter_mut().zip(octets(&b)?) {
                *x = if op == "|" { *x | y } else { *x & y };
            }
            Ok(Value::Scalar(ty, render(&bytes)))
        }
        _ => Err(SqlError::new("XX000", "invalid MAC operands")),
    }
}
