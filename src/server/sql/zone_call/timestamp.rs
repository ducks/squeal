use super::*;
use crate::sql::{clock_types, timestamptz, timetz, timezone::views};

fn resolve(name: &str, context: EvaluationContext) -> Option<TimeZone> {
    if let Some(zone) = TimeZone::from_name(name) {
        return Some(zone);
    }
    if let Some(east) = context
        .abbreviation_set
        .override_offset(name)
        .or_else(|| timetz::fixed_offset(name))
    {
        return Some(TimeZone::Fixed(east));
    }
    // Textual zone offsets follow POSIX west-positive convention.
    let upper = name.to_ascii_uppercase();
    let value = upper
        .strip_prefix("GMT")
        .or_else(|| upper.strip_prefix("UTC"))
        .unwrap_or(&upper);
    if value.len() <= 9 && value.starts_with(['+', '-']) {
        let micros = timestamptz::numeric_offset(value).ok()?;
        return Some(TimeZone::Fixed(-(micros / 1_000_000) as i32));
    }
    None
}

pub(super) fn calendar_zone(name: &str, context: EvaluationContext) -> Result<TimeZone> {
    if let Some(zone) =
        views::session_calendar_zone(context.timezone, name)?.or_else(|| resolve(name, context))
    {
        return Ok(zone);
    }
    let key = views::dynamic_zone(name).unwrap_or(name);
    views::canonical(key)?
        .map(TimeZone::Named)
        .ok_or_else(|| SqlError::new("22023", format!("time zone \"{name}\" not recognized")))
}

pub(super) fn evaluate(values: &[Value], ctx: EvaluationContext) -> Result<Value> {
    let invalid = || SqlError::new("XX000", "invalid timestamp zone operands");
    let (input, zone) = values.split_last().ok_or_else(invalid)?;
    match input {
        Value::Timestamp(t @ (i64::MIN | i64::MAX)) => return Ok(Value::Timestamptz(*t)),
        Value::Timestamptz(t @ (i64::MIN | i64::MAX)) => return Ok(Value::Timestamp(*t)),
        _ => {}
    }
    let zone = match zone {
        [] => ctx.timezone,
        [Value::Scalar(Scalar::Interval, text)] => {
            TimeZone::Fixed(clock_types::timestamp_zone_offset(text)?)
        }
        [Value::Text(name)] => {
            if let Some(key) = views::session_abbrev(ctx.timezone, name)? {
                let utc = match input {
                    Value::Timestamp(t) => ctx.timezone.local_to_utc(*t)?,
                    Value::Timestamptz(t) => *t,
                    _ => return Err(invalid()),
                };
                TimeZone::Fixed(views::offset_for(key, utc, Some(name))?)
            } else {
                match resolve(name, ctx) {
                    Some(zone) => zone,
                    None => match input {
                        Value::Timestamp(t) => {
                            let utc = views::local_to_utc(name, *t)?;
                            timestamptz::validate_input(utc)?;
                            return Ok(Value::Timestamptz(utc));
                        }
                        Value::Timestamptz(t) => TimeZone::Fixed(views::offset_at(name, *t)?),
                        _ => return Err(invalid()),
                    },
                }
            }
        }
        _ => return Err(invalid()),
    };
    match input {
        Value::Timestamp(t) => Ok(Value::Timestamptz(timestamptz::from_timestamp(*t, zone)?)),
        Value::Timestamptz(t) => Ok(Value::Timestamp(timestamptz::to_timestamp(*t, zone)?)),
        _ => Err(invalid()),
    }
}
