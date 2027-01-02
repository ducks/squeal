use super::{MAX_BYTES, limit};
use crate::sql::types::*;
use std::{iter::Peekable, str::Chars};

pub(super) fn literal(input: &str) -> String {
    let prefix = if input.contains('\\') { "E" } else { "" };
    let mut out = format!("{prefix}'");
    for c in input.chars() {
        if matches!(c, '\'' | '\\') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

fn number(chars: &mut Peekable<Chars<'_>>) -> Result<Option<usize>> {
    let mut value = None;
    while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
        let n = value
            .unwrap_or(0_i32)
            .checked_mul(10)
            .and_then(|n| n.checked_add(d as i32))
            .ok_or_else(|| SqlError::new("22003", "number is out of range"))?;
        value = Some(n);
        chars.next();
    }
    Ok(value.map(|n| n as usize))
}

fn index(position: usize) -> Result<usize> {
    position.checked_sub(1).ok_or_else(|| {
        SqlError::new(
            "22023",
            "format specifies argument 0, but arguments are numbered from 1",
        )
    })
}

fn argument<'a>(args: &'a [Value], next: &mut usize, position: Option<usize>) -> Result<&'a Value> {
    let slot = position.unwrap_or(*next);
    *next = slot + 1;
    args.get(slot)
        .ok_or_else(|| SqlError::new("22023", "too few arguments for format()"))
}

fn invalid(message: impl Into<String>) -> SqlError {
    SqlError::new("22023", message).hint("For a single \"%\" use \"%%\".")
}

pub(in crate::sql) fn render(
    fmt: &str,
    args: &[Value],
    context: EvaluationContext,
) -> Result<String> {
    let mut out = String::new();
    let mut chars = fmt.chars().peekable();
    let mut next = 0;
    while let Some(c) = chars.next() {
        if c != '%' || chars.next_if_eq(&'%').is_some() {
            out.push(c);
            if out.len() > MAX_BYTES {
                return Err(limit());
            }
            continue;
        }
        let mut width = number(&mut chars)?;
        let mut position = None;
        if width.is_some() && chars.next_if_eq(&'$').is_some() {
            position = width.take().map(index).transpose()?;
        }
        let mut left = false;
        let mut dynamic = None;
        if width.is_none() {
            while chars.next_if_eq(&'-').is_some() {
                left = true;
            }
            if chars.next_if_eq(&'*').is_some() {
                let argument = number(&mut chars)?;
                if argument.is_some() && chars.next_if_eq(&'$').is_none() {
                    return Err(SqlError::new(
                        "22023",
                        "width argument position must be ended by \"$\"",
                    ));
                }
                dynamic = Some(argument.map(index).transpose()?);
            } else {
                width = number(&mut chars)?;
            }
        }
        let kind = chars
            .next()
            .ok_or_else(|| invalid("unterminated format() type specifier"))?;
        if !matches!(kind, 's' | 'I' | 'L') {
            return Err(invalid(format!(
                "unrecognized format() type specifier \"{kind}\""
            )));
        }
        if let Some(slot) = dynamic {
            let text = argument(args, &mut next, slot)?.wire_with_context(context);
            let n = match text {
                Some(s) => crate::sql::integer::input(&s, Type::Int4)?,
                None => 0,
            };
            left |= n < 0;
            width = Some(n.unsigned_abs() as usize);
        }
        let value = argument(args, &mut next, position)?.wire_with_context(context);
        let rendered = match kind {
            'L' => value.map_or_else(|| "NULL".into(), |s| literal(&s)),
            'I' => crate::sql::regclass::quote(&value.ok_or_else(|| {
                SqlError::new(
                    "22004",
                    "null values cannot be formatted as an SQL identifier",
                )
            })?),
            _ => value.unwrap_or_default(),
        };
        let padding = width.unwrap_or(0).saturating_sub(rendered.chars().count());
        if out.len() + padding + rendered.len() > MAX_BYTES {
            return Err(limit());
        }
        if !left {
            out.extend(std::iter::repeat_n(' ', padding));
        }
        out.push_str(&rendered);
        if left {
            out.extend(std::iter::repeat_n(' ', padding));
        }
    }
    Ok(out)
}
