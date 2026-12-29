use super::{numeric, types::*};
mod input;
pub(super) use input::parse;

#[derive(Clone, Copy, PartialEq)]
enum Token {
    Digit(bool),
    Decimal,
    Group,
    Sign,
    Minus,
    Plus,
    Both,
    Brackets,
    Ordinal(bool),
    Scale,
    Literal(char),
}
use Token::*;

fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported number format")
}

fn tokens(mask: &str) -> Result<(Vec<Token>, bool)> {
    let mut result = Vec::new();
    let mut fill = false;
    let mut chars = mask.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().map(char::to_ascii_uppercase);
        let pair = match (c.to_ascii_uppercase(), next) {
            ('F', Some('M')) => {
                chars.next();
                fill = true;
                continue;
            }
            ('M', Some('I')) => Some(Minus),
            ('P', Some('L')) => Some(Plus),
            ('P', Some('R')) => Some(Brackets),
            ('S', Some('G')) => Some(Both),
            ('T', Some('H')) => Some(Ordinal(c == 'T')),
            _ => None,
        };
        if let Some(token) = pair {
            chars.next();
            result.push(token);
            continue;
        }
        result.push(match c.to_ascii_uppercase() {
            '0' | '9' => Digit(c == '0'),
            '.' | 'D' => Decimal,
            ',' | 'G' => Group,
            'S' => Sign,
            'V' => Scale,
            'L' => Literal(' '),
            '"' => {
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => result.push(Literal(chars.next().ok_or_else(unsupported)?)),
                        Some(t) => result.push(Literal(t)),
                        None => break,
                    }
                }
                continue;
            }
            '\\' if chars.peek() == Some(&'"') => {
                chars.next();
                Literal('"')
            }
            'B' => return Err(unsupported()),
            _ => Literal(c),
        });
    }
    if result.iter().filter(|t| **t == Decimal).count() > 1 {
        return Err(SqlError::new("42601", "multiple decimal points"));
    }
    if result.contains(&Scale) && result.contains(&Decimal) {
        return Err(SqlError::new(
            "42601",
            r#"cannot use "V" and decimal point together"#,
        ));
    }
    if result.iter().filter(|t| **t == Sign).count() > 1 {
        return Err(SqlError::new("42601", r#"cannot use "S" twice"#));
    }
    if (result.contains(&Sign) || result.contains(&Brackets))
        && result
            .iter()
            .filter(|t| matches!(t, Sign | Brackets | Both | Minus | Plus))
            .count()
            > 1
    {
        return Err(unsupported());
    }
    Ok((result, fill))
}

fn roman(mut n: i64, fill: bool, lower: bool) -> String {
    if !(1..=3999).contains(&n) {
        return "#".repeat(15);
    }
    let mut out = String::new();
    for (value, symbol) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= value {
            n -= value;
            out.push_str(symbol);
        }
    }
    if lower {
        out.make_ascii_lowercase();
    }
    if fill { out } else { format!("{out:>15}") }
}

fn float(value: &Value) -> Result<(f64, usize)> {
    match value {
        Value::Float4(v) => Ok((v.get().into(), 6)),
        Value::Float8(v) => Ok((v.get(), 15)),
        _ => Err(unsupported()),
    }
}

fn scientific(value: &Value, mask: &str) -> Result<String> {
    let (whole, fraction) = mask.split_once('.').unwrap_or((mask, ""));
    if whole != "9" || !fraction.bytes().all(|c| c == b'9') || fraction.len() > 64 {
        return Err(unsupported());
    }
    let precision = fraction.len();
    let special = || Ok(format!(" #.{}", "#".repeat(precision + 4)));
    let (digits, exponent) = match value {
        Value::Numeric(n) => {
            let text = n.clone().abs().output();
            let Some(start) = text.find(|c: char| matches!(c, '1'..='9')) else {
                if text.starts_with('0') {
                    return scientific(&Value::Integer(0), mask);
                }
                return special();
            };
            // Normalize before rounding so very small decimals retain their significant digits.
            let point = text.find('.').unwrap_or(text.len());
            let exp = point as i32 - start as i32 - i32::from(start < point);
            // Use only significant digits through the first rounding digit.
            // Normalizing a fully expanded integer can exceed the scale limit.
            let digits: String = text[start..]
                .chars()
                .filter(|&c| c != '.')
                .take(precision + 2)
                .collect();
            let sign = if n.output().starts_with('-') { "-" } else { "" };
            let mut mantissa = numeric::input(&format!("{sign}{digits}e-{}", digits.len() - 1))?;
            mantissa.round_scale(precision as i16);
            (mantissa.output(), exp)
        }
        _ => {
            let text = if let Value::Integer(n) = value {
                format!("{n:.precision$e}")
            } else {
                let (v, _) = float(value)?;
                if !v.is_finite() {
                    return special();
                }
                format!("{v:.precision$e}")
            };
            let (digits, exp) = text.split_once('e').ok_or_else(unsupported)?;
            (digits.to_string(), exp.parse().map_err(|_| unsupported())?)
        }
    };
    let sign = if digits.starts_with('-') { "" } else { " " };
    Ok(format!("{sign}{digits}e{exponent:+03}"))
}

fn count(items: &[Token]) -> usize {
    items.iter().filter(|t| matches!(t, Digit(_))).count()
}

fn fixed(value: &Value, bigint: bool, power: usize, precision: usize) -> Result<(String, usize)> {
    let digits = match value {
        Value::Integer(v) => {
            let power = power as u32;
            let n = if bigint {
                10_i64
                    .checked_pow(power)
                    .and_then(|f| v.checked_mul(f))
                    .ok_or_else(|| SqlError::new("22003", "bigint out of range"))?
            } else {
                i64::from(
                    10_i32
                        .checked_pow(power)
                        .and_then(|f| (*v as i32).checked_mul(f))
                        .ok_or_else(|| SqlError::new("22003", "integer out of range"))?,
                )
            };
            if precision == 0 {
                n.to_string()
            } else {
                format!("{n}.{}", "0".repeat(precision))
            }
        }
        Value::Numeric(v) => {
            let mut n = if power == 0 {
                v.clone()
            } else {
                v.multiply(&numeric::input(&format!("1e{power}"))?)?
            };
            n.round_scale(i16::try_from(precision).map_err(|_| unsupported())?);
            n.output()
        }
        _ => {
            let (mut v, limit) = float(value)?;
            if power > 0 {
                v *= 10f64.powi(power as i32);
                if !v.is_finite() {
                    return Err(unsupported());
                }
            }
            let width = if v.is_infinite() {
                8
            } else {
                format!("{:.0}", v.abs()).len()
            };
            let precision = precision.min(limit.saturating_sub(width));
            let text = if v.is_infinite() {
                if v < 0. { "-Infinity" } else { "Infinity" }.to_string()
            } else {
                format!("{v:.precision$}")
            };
            return Ok((text, precision));
        }
    };
    Ok((digits, precision))
}

pub(super) fn ordinal(n: u64, upper: bool) -> String {
    let suffix = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    if upper {
        suffix.to_ascii_uppercase()
    } else {
        suffix.into()
    }
}

pub(super) fn format(value: &Value, mask: &str, bigint: bool) -> Result<String> {
    if mask.is_empty() {
        return Ok(String::new());
    }
    if mask.len() >= 1024 * 1024 {
        return Err(SqlError::new("54000", "integer format exceeds limit"));
    }
    let upper = mask.to_ascii_uppercase();
    if matches!(upper.as_str(), "RN" | "FMRN") {
        let n = match value {
            Value::Integer(v) => *v,
            Value::Numeric(n) => n.integer(Type::Int4).unwrap_or(0),
            _ => float(value)?.0.round_ties_even() as i64,
        };
        return Ok(roman(n, upper.starts_with("FM"), mask.ends_with("rn")));
    }
    if upper.ends_with("EEEE") {
        if upper.contains("FM") {
            return Err(
                SqlError::new("42601", r#""EEEE" is incompatible with other formats"#).detail(
                    r#""EEEE" may only be used together with digit and decimal point patterns."#,
                ),
            );
        }
        return scientific(value, &mask[..mask.len() - 4]);
    }
    if !mask.contains('"') && (upper.contains("RN") || upper.contains("EEEE")) {
        return Err(unsupported());
    }
    let (items, fill) = tokens(mask)?;
    let point = items
        .iter()
        .position(|t| *t == Decimal)
        .unwrap_or(items.len());
    let width = count(&items[..point]);
    if width == 0 && items.iter().all(|t| matches!(t, Literal(_))) {
        return Ok(items
            .iter()
            .filter_map(|t| if let Literal(c) = t { Some(c) } else { None })
            .collect());
    }
    if width == 0 {
        return Err(unsupported());
    }
    let power = if let Some(i) = items.iter().position(|t| *t == Scale) {
        if point < items.len() || items[i + 1..].contains(&Scale) {
            return Err(unsupported());
        }
        count(&items[i + 1..])
    } else {
        0
    };
    let (text, precision) = fixed(value, bigint, power, count(&items[point..]))?;
    let negative = text.starts_with('-');
    let magnitude = text.trim_start_matches('-');
    let (digits, fraction) = magnitude.split_once('.').unwrap_or((magnitude, ""));
    let significant = fraction.trim_end_matches('0').len();
    let mut frac = 0;
    let over = digits.len() > width;
    let padding = width.saturating_sub(digits.len());
    let first_zero = items[..point]
        .iter()
        .position(|t| *t == Digit(true))
        .map(|i| count(&items[..i]))
        .unwrap_or(width);
    let leading = padding.min(first_zero);
    let explicit = items.iter().any(|t| matches!(t, Both | Minus | Sign));
    let last_required = items.iter().rposition(|t| *t == Digit(true));
    let show_fraction = !fraction.is_empty()
        && (!fill || significant > 0 || last_required.is_some_and(|i| i > point));
    let hide_zero = digits == "0" && first_zero == width && show_fraction;
    let brackets = items.contains(&Brackets);
    let mut out = String::new();
    let mut pos = 0;
    let sign = if negative { '-' } else { '+' };
    let blank = if fill { "" } else { " " };
    // A suppressed zero delays its sign until the decimal separator.
    let prefix = if brackets {
        if negative { "<" } else { blank }
    } else if !explicit {
        if negative { "-" } else { blank }
    } else if items
        .iter()
        .position(|t| *t == Sign)
        .is_some_and(|i| count(&items[..i]) == 0)
    {
        if negative { "-" } else { "+" }
    } else {
        ""
    };
    for (i, t) in items.iter().enumerate() {
        match *t {
            Digit(_) if i > point => {
                if frac < precision
                    && (over
                        || frac < fraction.len()
                            && (!fill
                                || frac < significant
                                || last_required.is_some_and(|last| i <= last)))
                {
                    out.push(if over {
                        '#'
                    } else {
                        fraction.as_bytes()[frac] as char
                    });
                }
                frac += 1;
            }
            Digit(_) => {
                if pos < leading || hide_zero {
                    out.push_str(blank);
                } else {
                    if pos == leading {
                        out.push_str(prefix)
                    }
                    out.push(if over {
                        '#'
                    } else if pos < padding {
                        '0'
                    } else {
                        digits.as_bytes()[pos - padding] as char
                    });
                }
                pos += 1;
            }
            Decimal if over || !fraction.is_empty() => {
                if hide_zero {
                    out.push_str(prefix)
                }
                out.push('.')
            }
            Decimal => {}
            Group if pos <= leading => out.push_str(blank),
            Group => out.push(','),
            Literal(c) => out.push(c),
            Both => out.push(sign),
            Sign if pos > 0 => out.push(sign),
            Minus => out.push_str(if negative { "-" } else { blank }),
            Plus => out.push_str(if !negative { "+" } else { blank }),
            Brackets => out.push_str(if negative { ">" } else { blank }),
            Ordinal(upper) if !negative && !over && point == items.len() => out.push_str(&ordinal(
                digits[digits.len().saturating_sub(2)..]
                    .parse()
                    .map_err(|_| {
                        SqlError::new("22P02", format!(r#""{digits}" is not a number"#))
                    })?,
                upper,
            )),
            Scale | Ordinal(_) | Sign => {}
        }
    }
    Ok(out)
}
