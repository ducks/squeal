use super::types::*;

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
    SqlError::new("0A000", "unsupported integer format")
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
                        None => return Err(unsupported()),
                    }
                }
                continue;
            }
            _ if !c.is_ascii_alphanumeric() => Literal(c),
            _ => return Err(unsupported()),
        });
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

fn scientific(n: i64, mask: &str) -> Result<String> {
    let (whole, fraction) = mask.split_once('.').unwrap_or((mask, ""));
    if whole != "9" || !fraction.bytes().all(|c| c == b'9') || fraction.len() > 64 {
        return Err(unsupported());
    }
    let precision = fraction.len();
    let value = format!("{n:.precision$e}");
    let (digits, exponent) = value.split_once('e').ok_or_else(unsupported)?;
    let sign = if n >= 0 { " " } else { "" };
    Ok(format!("{sign}{digits}e+{exponent:0>2}"))
}

fn ordinal(n: u64, upper: bool) -> String {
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

pub(super) fn format(mut n: i64, mask: &str, bigint: bool) -> Result<String> {
    if mask.is_empty() {
        return Ok(String::new());
    }
    if mask.len() >= 1024 * 1024 {
        return Err(SqlError::new("54000", "integer format exceeds limit"));
    }
    let upper = mask.to_ascii_uppercase();
    if matches!(upper.as_str(), "RN" | "FMRN") {
        return Ok(roman(n, upper.starts_with("FM"), mask.ends_with("rn")));
    }
    if upper.ends_with("EEEE") {
        return scientific(n, &mask[..mask.len() - 4]);
    }
    let (items, fill) = tokens(mask)?;
    let point = items
        .iter()
        .position(|t| *t == Decimal)
        .unwrap_or(items.len());
    let count = |s: &[Token]| s.iter().filter(|t| matches!(t, Digit(_))).count();
    let width = count(&items[..point]);
    if width == 0 || items.iter().filter(|t| **t == Decimal).count() > 1 {
        return Err(unsupported());
    }
    if let Some(i) = items.iter().position(|t| *t == Scale) {
        if point < items.len() || items[i + 1..].contains(&Scale) {
            return Err(unsupported());
        }
        let power = count(&items[i + 1..]) as u32;
        n = if bigint {
            10_i64
                .checked_pow(power)
                .and_then(|factor| n.checked_mul(factor))
                .ok_or_else(|| SqlError::new("22003", "bigint out of range"))?
        } else {
            i64::from(
                10_i32
                    .checked_pow(power)
                    .and_then(|factor| (n as i32).checked_mul(factor))
                    .ok_or_else(|| SqlError::new("22003", "integer out of range"))?,
            )
        };
    }
    let digits = n.unsigned_abs().to_string();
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
    let show_fraction = point < items.len() && (!fill || last_required.is_some_and(|i| i > point));
    let hide_zero = n == 0 && first_zero == width && show_fraction;
    let brackets = items.contains(&Brackets);
    let mut out = String::new();
    let mut pos = 0;
    let sign = if n < 0 { '-' } else { '+' };
    let blank = if fill { "" } else { " " };
    for (i, t) in items.iter().enumerate() {
        match *t {
            Digit(_) if i > point => {
                if !fill || over || last_required.is_some_and(|last| i <= last) {
                    out.push(if over { '#' } else { '0' });
                }
            }
            Digit(_) => {
                if pos < leading {
                    out.push_str(blank);
                } else {
                    if pos == leading {
                        if brackets {
                            out.push_str(if n < 0 { "<" } else { blank });
                        } else if !explicit {
                            out.push_str(if n < 0 { "-" } else { blank });
                        } else if let Some(loc) = items.iter().position(|t| *t == Sign) {
                            if count(&items[..loc]) == 0 {
                                out.push(sign);
                            }
                        }
                    }
                    if hide_zero {
                        out.push_str(blank);
                    } else {
                        out.push(if over {
                            '#'
                        } else if pos < padding {
                            '0'
                        } else {
                            digits.as_bytes()[pos - padding] as char
                        });
                    }
                }
                pos += 1;
            }
            Decimal => out.push('.'),
            Group if pos <= leading => out.push_str(blank),
            Group => out.push(','),
            Literal(c) => out.push(c),
            Both => out.push(sign),
            Sign if pos > 0 => out.push(sign),
            Minus => out.push_str(if n < 0 { "-" } else { blank }),
            Plus => out.push_str(if n >= 0 { "+" } else { blank }),
            Brackets => out.push_str(if n < 0 { ">" } else { blank }),
            Ordinal(upper) if n >= 0 && !over && point == items.len() => {
                out.push_str(&ordinal(n as u64, upper))
            }
            Scale | Ordinal(_) | Sign => {}
        }
    }
    Ok(out)
}
