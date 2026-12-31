use super::{DAY, HOUR, MINUTE, Result, SECOND, SqlError};
use crate::sql::{timestamp, timestamptz};

const FREE: &str = include_str!("../../../../data/timezone/time-zones.txt");
const DATED: &str = include_str!("../../../../data/timezone/dated-time-zones.txt");

pub(super) fn parse(original: &str) -> Result<i128> {
    Ok(parse_parts(original, "time")?.micros)
}

pub(in crate::sql) struct Parts {
    pub micros: i128,
    pub date: Option<i64>,
    pub zone: String,
    pub offset: Option<i32>,
}

pub(in crate::sql) fn parse_parts(original: &str, ty: &str) -> Result<Parts> {
    let invalid = || {
        SqlError::new(
            "22007",
            format!("invalid input syntax for type {ty}: \"{original}\""),
        )
    };
    let field = || {
        SqlError::new(
            "22008",
            format!("date/time field value out of range: \"{original}\""),
        )
    };
    let lower = original.trim_ascii().to_ascii_lowercase();
    if lower == "allballs" {
        return Ok(Parts {
            micros: 0,
            date: None,
            zone: String::new(),
            offset: Some(0),
        });
    }
    let mut text = lower.as_str();
    let mut midnight = None;
    if let Some((date, rest)) = text.split_once(|c: char| c.is_ascii_whitespace()) {
        if date
            .strip_prefix('j')
            .is_some_and(|j| !j.is_empty() && j.bytes().all(|b| b.is_ascii_digit()))
        {
            let day = crate::sql::date::input(date).map_err(|_| field())?;
            midnight = Some(crate::sql::date::to_timestamp(day).map_err(|_| field())?);
            text = rest.trim_ascii_start();
        } else if date.matches('-').count() == 2 && !date.contains(':') {
            midnight = Some(timestamp::input(date).map_err(|error| {
                if error.code == "22008" {
                    field()
                } else {
                    invalid()
                }
            })?);
            text = rest.trim_ascii_start();
        }
    }
    // ISO 8601 permits an explicit time designator, also after a date.
    if let Some(clock) = text.strip_prefix('t') {
        text = clock.trim_ascii_start();
    }
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, ':' | '.')))
        .unwrap_or(text.len());
    let (clock, suffix) = text.split_at(end);
    let mut zone = suffix.trim_ascii_start();
    let mut pm = None;
    if let Some(rest) = zone
        .strip_prefix("pm")
        .or_else(|| zone.strip_prefix("am"))
        .filter(|rest| rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_whitespace()))
    {
        pm = Some(zone.starts_with("pm"));
        zone = rest.trim_ascii_start();
    }
    // TIME discards the offset after checking that it can be determined.
    let mut offset = None;
    if zone.starts_with(['+', '-']) {
        let us = timestamptz::numeric_offset(zone).map_err(|e| {
            if e.code == "22009" {
                SqlError::new(
                    "22009",
                    format!("time zone displacement out of range: \"{original}\""),
                )
            } else {
                invalid()
            }
        })?;
        offset = Some((us / 1_000_000) as i32);
    } else if !zone.is_empty() && !FREE.lines().any(|name| name == zone) {
        if DATED.lines().any(|name| name == zone) {
            if midnight.is_none() {
                return Err(invalid());
            }
        } else if zone.contains('/') {
            return Err(SqlError::new(
                "22023",
                format!("time zone \"{zone}\" not recognized"),
            ));
        } else {
            return Err(invalid());
        }
    }
    let (whole, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let parts: Vec<_> = whole.split(':').collect();
    let (h, m, s) = match parts.as_slice() {
        [h, m, s] => (*h, *m, *s),
        [m, s] if !fraction.is_empty() => ("0", *m, *s),
        [h, m] => (*h, *m, "0"),
        [n] if n.len() == 4 => (&n[..2], &n[2..], "0"),
        [n] if n.len() == 6 => (&n[..2], &n[2..4], &n[4..]),
        _ => return Err(invalid()),
    };
    let number = |digits: &str| -> Result<i128> {
        if digits.is_empty() {
            return Err(invalid());
        }
        digits.parse::<u32>().map(i128::from).map_err(|_| field())
    };
    let (mut hour, minute, second) = (number(h)?, number(m)?, number(s)?);
    if let Some(pm) = pm {
        if hour > 12 {
            return Err(field());
        }
        hour = hour % 12 + if pm { 12 } else { 0 };
    }
    let micros = if fraction.is_empty() {
        0
    } else {
        if !fraction.bytes().all(|c| c.is_ascii_digit()) {
            return Err(invalid());
        }
        // Fractional seconds are rounded to nearest-even before typmod rounding.
        let decimal = format!("0.{fraction}")
            .parse::<f64>()
            .map_err(|_| invalid())?;
        (decimal * 1_000_000.0).round_ties_even() as i128
    };
    let total = hour * HOUR + minute * MINUTE + second * SECOND + micros;
    if minute >= 60 || second > 60 || total > DAY {
        return Err(field());
    }
    Ok(Parts {
        micros: total,
        date: midnight,
        zone: zone.into(),
        offset,
    })
}
