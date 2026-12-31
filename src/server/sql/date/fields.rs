use super::*;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Order {
    #[default]
    Mdy,
    Dmy,
    Ymd,
}

fn month(s: &str) -> Option<i64> {
    [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ]
    .iter()
    .position(|m| s.eq_ignore_ascii_case(m) || s.eq_ignore_ascii_case(&m[..3]))
    .map(|index| index as i64 + 1)
}

pub(super) fn decode(
    text: &str,
    original: &str,
    order: Order,
    bc: bool,
) -> Result<(i64, i64, i64)> {
    let syntax = || {
        SqlError::new(
            "22007",
            format!("invalid input syntax for type date: \"{original}\""),
        )
    };
    let field = || {
        SqlError::new(
            "22008",
            format!("date/time field value out of range: \"{original}\""),
        )
    };
    let number = |s: &str| {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(syntax());
        }
        s.parse::<i64>().map_err(|_| field())
    };
    if let Some(j) = text
        .strip_prefix(['J', 'j'])
        .filter(|s| s.starts_with(|c: char| c.is_ascii_digit()))
    {
        let value = number(j)?;
        if value >= EPOCH + END as i64 || bc {
            return Err(field());
        }
        return Ok(super::super::timestamp::julian_to_date(value));
    }
    if let Some((y, ordinal)) = text
        .split_once('.')
        .filter(|(y, d)| y.len() >= 3 && d.len() == 3 && !d.contains('.'))
    {
        let y = number(y)?;
        let n = number(ordinal)?;
        if !(1..=5874897).contains(&y) || !(1..=366).contains(&n) || bc {
            return Err(field());
        }
        let j = super::super::timestamp::date_to_julian(y, 1, 1);
        return Ok(super::super::timestamp::julian_to_date(j + n - 1));
    }
    let (year, month, day) =
        if matches!(text.len(), 6 | 8..=11) && text.bytes().all(|c| c.is_ascii_digit()) {
            let split = text.len() - 4;
            (
                &text[..split],
                number(&text[split..split + 2])?,
                number(&text[split + 2..])?,
            )
        } else {
            // A delimited date is scanned as one token, unlike whitespace-separated fields.
            let delim = text.chars().find(|c| matches!(c, '-' | '/' | '.'));
            let parts: Vec<_> = if let Some(c) = delim {
                text.split(c).take(4).collect()
            } else {
                text.split_ascii_whitespace()
                    .map(|s| s.strip_suffix(',').unwrap_or(s))
                    .take(4)
                    .collect()
            };
            let [a, b, c] = parts.as_slice() else {
                return Err(syntax());
            };
            if let Some(m) = month(a).or_else(|| month(b)).or_else(|| month(c)) {
                let (first, second) = if month(a).is_some() {
                    (*b, *c)
                } else if month(b).is_some() {
                    if delim.is_none() && a.len() <= 2 && order == Order::Mdy && number(a)? > 12 {
                        return Err(syntax());
                    }
                    (*a, *c)
                } else {
                    if delim.is_some() || (a.len() <= 2 && order != Order::Ymd) {
                        return Err(syntax());
                    }
                    (*a, *b)
                };
                if first.len() >= 3 || (order == Order::Ymd && second.len() <= 2) {
                    (first, m, number(second)?)
                } else {
                    (second, m, number(first)?)
                }
            } else if a.len() >= 3 || order == Order::Ymd {
                (*a, number(b)?, number(c)?)
            } else if order == Order::Dmy {
                (*c, number(b)?, number(a)?)
            } else {
                (*c, number(a)?, number(b)?)
            }
        };
    let mut y = number(year)?;
    if !bc && year.len() <= 2 {
        y += if y < 70 { 2000 } else { 1900 };
    }
    Ok((y, month, day))
}
