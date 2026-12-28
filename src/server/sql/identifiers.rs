use super::{
    array::{Array, Dimension, Element},
    bind::{Bound, Kind, coerce},
    functions::Function,
    types::*,
};

const MAX_BYTES: usize = 1024 * 1024;

fn limit() -> SqlError {
    SqlError::new("54000", "identifier or text result exceeds limit")
}

fn parse(input: &str, strict: bool) -> Result<Value> {
    let invalid = || {
        SqlError::new(
            "22023",
            format!("string is not a valid identifier: \"{input}\""),
        )
    };
    let start = |c: char| c == '_' || c.is_ascii_alphabetic() || !c.is_ascii();
    let space = |c: &char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c');
    if input.len() > MAX_BYTES {
        return Err(limit());
    }
    let mut chars = input.chars().peekable();
    let mut values = Vec::new();
    loop {
        while chars.next_if(space).is_some() {}
        if values.len() == 10_000 {
            return Err(limit());
        }
        let mut name = String::new();
        if chars.next_if_eq(&'"').is_some() {
            loop {
                match chars.next() {
                    Some('"') if chars.next_if_eq(&'"').is_none() => break,
                    Some(c) => name.push(c),
                    None => return Err(invalid().detail("String has unclosed double quotes.")),
                }
            }
            if name.is_empty() {
                return Err(invalid().detail("Quoted identifier must not be empty."));
            }
        } else if chars.peek().is_some_and(|&c| start(c)) {
            while let Some(c) = chars.next_if(|&c| start(c) || c == '$' || c.is_ascii_digit()) {
                name.push(c.to_ascii_lowercase());
            }
        } else if chars.peek() == Some(&'.') {
            return Err(invalid().detail("No valid identifier before \".\"."));
        } else if !values.is_empty() {
            return Err(invalid().detail("No valid identifier after \".\"."));
        } else {
            return Err(invalid());
        }
        values.push(Value::Text(name));
        while chars.next_if(space).is_some() {}
        if chars.next_if_eq(&'.').is_none() {
            if strict && chars.peek().is_some() {
                return Err(invalid());
            }
            break;
        }
    }
    Ok(Value::Array(Box::new(Array {
        element: Element::Text,
        dimensions: vec![Dimension {
            lower: 1,
            length: values.len(),
        }],
        values,
    })))
}

pub(super) fn bind(
    function: Function,
    name: &str,
    mut args: Vec<Bound>,
    position: usize,
) -> Result<Bound> {
    let invalid =
        || SqlError::new("42883", format!("unsupported function signature: {name}")).at(position);
    let result = match (function, args.len()) {
        (Function::ArrayToString, 2 | 3) => Type::Text,
        (Function::ParseIdent, 1 | 2) => Type::Array(Element::Text),
        (Function::ToChar, 2) | (Function::Repeat, 2) | (Function::Format, 1..=64) => Type::Text,
        _ => return Err(invalid()),
    };
    for (i, arg) in args.iter_mut().enumerate() {
        let target = match (function, i) {
            (Function::ArrayToString, 0) if matches!(arg.ty, Type::Array(_)) => continue,
            (Function::ArrayToString, 0) => return Err(invalid()),
            (Function::ArrayToString, _) => Type::Text,
            (Function::ToChar, 0) if arg.ty == Type::Date => Type::Date,
            (Function::ToChar, 0) if arg.ty != Type::Unknown => Type::Int4,
            (Function::ToChar, 0) => return Err(invalid()),
            (Function::ToChar, 1) => Type::Text,
            (_, 0) => Type::Text,
            (Function::ParseIdent, 1) => Type::Bool,
            (Function::Repeat, 1) => Type::Int4,
            _ if arg.ty != Type::Unknown => continue,
            _ => Type::Text,
        };
        if !(arg.ty == target
            || arg.ty == Type::Unknown
            || (target == Type::Text && matches!(arg.ty, Type::Name | Type::Varchar(_)))
            || (target == Type::Int4 && arg.ty == Type::Int2))
        {
            return Err(invalid());
        }
        *arg = coerce(arg.clone(), target)?;
    }
    Ok(Bound {
        kind: Kind::Identifier(function, args),
        ty: result,
        label: name.into(),
    })
}

pub(super) fn evaluate(
    function: Function,
    values: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    match (function, values) {
        (Function::ArrayToString, [Value::Array(array), Value::Text(delimiter), rest @ ..]) => {
            let null = match rest {
                [Value::Text(v)] => Some(v.as_str()),
                _ => None,
            };
            let mut result = String::new();
            let mut first = true;
            for value in &array.values {
                let text = value.wire_with_context(context);
                let Some(part) = text.as_deref().or(null) else {
                    continue;
                };
                if result.len() + part.len() + if first { 0 } else { delimiter.len() } > MAX_BYTES {
                    return Err(limit());
                }
                if !first {
                    result.push_str(delimiter);
                }
                result.push_str(part);
                first = false;
            }
            Ok(Value::Text(result))
        }
        (Function::Format, [Value::Text(fmt), args @ ..]) => {
            let mut out = String::new();
            let mut chars = fmt.chars();
            let mut args = args.iter();
            while let Some(c) = chars.next() {
                if c != '%' {
                    out.push(c);
                } else {
                    match chars.next() {
                        Some('%') => out.push('%'),
                        Some(kind @ ('I' | 's')) => {
                            let value = args
                                .next()
                                .ok_or_else(|| {
                                    SqlError::new("22023", "too few arguments for format()")
                                })?
                                .wire_with_context(context);
                            if kind == 'I' {
                                let name = value.ok_or_else(|| {
                                    SqlError::new(
                                        "22004",
                                        "null values cannot be formatted as an SQL identifier",
                                    )
                                })?;
                                out.push_str(&super::regclass::quote(&name));
                            } else {
                                out.push_str(&value.unwrap_or_default());
                            }
                        }
                        _ => return Err(SqlError::new("0A000", "unsupported format specifier")),
                    }
                }
                if out.len() > MAX_BYTES {
                    return Err(limit());
                }
            }
            Ok(Value::Text(out))
        }
        (_, args) if args.contains(&Value::Null) => Ok(Value::Null),
        (Function::ParseIdent, [Value::Text(input)]) => parse(input, true),
        (Function::ParseIdent, [Value::Text(input), Value::Bool(strict)]) => parse(input, *strict),
        (Function::ToChar, [Value::Date(d), Value::Text(mask)]) => {
            super::date::month_name(*d, mask)
        }
        (Function::ToChar, [Value::Integer(n), Value::Text(mask)]) => integer_format(*n, mask),
        (Function::Repeat, [Value::Text(text), Value::Integer(count)]) => {
            let count = (*count).max(0) as usize;
            if text.len().saturating_mul(count) > MAX_BYTES {
                return Err(limit());
            }
            Ok(Value::Text(text.repeat(count)))
        }
        _ => Err(SqlError::new(
            "XX000",
            "invalid identifier function operands",
        )),
    }
}

pub(super) fn concat(left: Value, right: Value) -> Result<Value> {
    match (left, right) {
        (_, Value::Null) | (Value::Null, _) => Ok(Value::Null),
        (Value::Text(mut a), Value::Text(b)) => {
            if a.len() + b.len() > MAX_BYTES {
                return Err(limit());
            }
            a.push_str(&b);
            Ok(Value::Text(a))
        }
        _ => Err(SqlError::new(
            "XX000",
            "invalid text concatenation operands",
        )),
    }
}

fn integer_format(n: i64, mask: &str) -> Result<Value> {
    if mask.is_empty() {
        return Ok(Value::Text(String::new()));
    }
    let (whole, scale) = mask.split_once(['V', 'v']).unwrap_or((mask, ""));
    if whole.is_empty() || !whole.bytes().chain(scale.bytes()).all(|b| b == b'9') {
        return Err(SqlError::new("0A000", "unsupported integer format"));
    }
    let width = whole.len() + scale.len();
    if width >= MAX_BYTES {
        return Err(limit());
    }
    // PostgreSQL converts the multiplier to int4 before multiplying, even for zero.
    let overflow = || SqlError::new("22003", "integer out of range");
    let factor = 10_i32
        .checked_pow(scale.len() as u32)
        .ok_or_else(overflow)?;
    let value = i32::try_from(n)
        .ok()
        .and_then(|v| v.checked_mul(factor))
        .ok_or_else(overflow)?;
    let mut digits = value.unsigned_abs().to_string();
    if digits.len() > width {
        digits = "#".repeat(width);
    }
    let sign = if value < 0 { '-' } else { ' ' };
    Ok(Value::Text(format!(
        "{}{sign}{digits}",
        " ".repeat(width - digits.len())
    )))
}
