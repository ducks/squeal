//! make_timestamptz interprets a signed displacement east of UTC.
//! Named POSIX rules count west, as they do for AT TIME ZONE.
use super::*;
use crate::sql::{timestamptz, timezone::views};

fn numeric(name: &str) -> Result<i32> {
    let overflow = || {
        SqlError::new(
            "22023",
            format!("numeric time zone \"{name}\" out of range"),
        )
    };
    let invalid = || SqlError::new("22023", format!("time zone \"{name}\" not recognized"));
    let number = |field: &str| {
        if field.is_empty() {
            return Ok(0);
        }
        if !field.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid());
        }
        field.parse::<i32>().map_err(|_| overflow())
    };
    let mut fields = name[1..].split(':');
    let mut hours = number(fields.next().unwrap())?;
    let (minutes, seconds) = if let Some(minutes) = fields.next() {
        (number(minutes)?, number(fields.next().unwrap_or(""))?)
    } else if name.len() > 3 {
        // Compact offsets use the final two digits as minutes.
        let minutes = hours % 100;
        hours /= 100;
        (minutes, 0)
    } else {
        (0, 0)
    };
    if hours > 15 || minutes > 59 || seconds > 59 {
        return Err(overflow());
    }
    if fields.next().is_some() {
        return Err(invalid());
    }
    let east = hours * 3600 + minutes * 60 + seconds;
    Ok(if name.starts_with('-') { -east } else { east })
}

pub(super) fn instant(local: i64, zone: &[Value], context: EvaluationContext) -> Result<i64> {
    let name = match zone {
        [] => return timestamptz::from_timestamp(local, context.timezone),
        [Value::Text(name)] => name,
        _ => return Err(SqlError::new("XX000", "invalid constructor zone")),
    };
    // PostgreSQL copies into a TZ_STRLEN_MAX + 1 byte C string buffer.
    let mut end = name.len().min(255);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    let name = &name[..end];
    if name.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return Err(SqlError::new(
            "22023",
            format!("invalid input syntax for type numeric time zone: \"{name}\""),
        )
        .hint("Numeric time zones must have \"-\" or \"+\" as first character."));
    }
    if name.starts_with(['+', '-']) {
        return timestamptz::from_timestamp(local, TimeZone::Fixed(numeric(name)?));
    }
    let named = super::timestamp::evaluate(
        &[Value::Text(name.to_owned()), Value::Timestamp(local)],
        context,
    );
    match named {
        Ok(Value::Timestamptz(value)) => Ok(value),
        Err(e) if e.code == "22023" => {
            // PostgreSQL uses these transition dates if a DST abbreviation
            // is present but the POSIX specification omits both rules.
            let zone = jiff::tz::TimeZone::posix(name)
                .or_else(|_| jiff::tz::TimeZone::posix(&format!("{name},M3.2.0,M11.1.0")))
                .map_err(|_| e)?;
            let utc = views::posix_to_utc(&zone, local)?;
            timestamptz::validate_input(utc)?;
            Ok(utc)
        }
        Err(e) => Err(e),
        _ => Err(SqlError::new(
            "XX000",
            "invalid timestamp constructor result",
        )),
    }
}
