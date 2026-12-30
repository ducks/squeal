//! Calendar and clock fields use local time. Epoch uses the original instant.
use super::{
    clock_types::scaled_part, date, float8::Float8, numeric, timezone::TimeZone, types::*,
};

const SECOND: i64 = 1_000_000;
const MINUTE: i64 = 60 * SECOND;
const DAY: i64 = 1440 * MINUTE;
const UNIX_OFFSET: i64 = 946_684_800 * SECOND;

pub(super) fn part(
    field: &str,
    timestamp: i64,
    float: bool,
    zone: Option<TimeZone>,
) -> Result<Value> {
    use date::DateField::*;
    let infinite = matches!(timestamp, i64::MAX | i64::MIN);
    let ty = if zone.is_some() {
        Type::Timestamptz(None)
    } else {
        Type::Timestamp(None)
    };
    let unit = date::date_field(field, ty, infinite)?;
    if infinite {
        return date::calendar_part(unit, date::from_timestamp(timestamp), float);
    }
    if matches!(unit, Epoch) {
        return epoch(timestamp, float);
    }
    let east = match zone {
        Some(zone) => i64::from(zone.offset(timestamp)?.0),
        None => 0,
    };
    // A displayed date can be one day outside the range of a plain
    // timestamp when an offset crosses a UTC endpoint.
    let local = timestamp
        .checked_add(east * SECOND)
        .ok_or_else(|| SqlError::new("22008", "timestamp out of range"))?;
    let day = date::from_timestamp(local);
    let micros = local.rem_euclid(DAY);
    let minute_micros = i128::from(micros % MINUTE);
    match unit {
        Hour => scaled_part(i128::from(micros / (60 * MINUTE)), 0, float, false),
        Minute => scaled_part(i128::from(micros / MINUTE % 60), 0, float, false),
        Second => scaled_part(minute_micros, 6, float, false),
        Millisecond => scaled_part(minute_micros, 3, float, false),
        Microsecond => scaled_part(minute_micros, 0, float, false),
        Timezone => scaled_part(i128::from(east), 0, float, false),
        TimezoneHour => scaled_part(i128::from(east / 3600), 0, float, false),
        TimezoneMinute => scaled_part(i128::from(east / 60 % 60), 0, float, false),
        Julian => julian(day, micros, float),
        _ => date::calendar_part(unit, day, float),
    }
}

fn epoch(timestamp: i64, float: bool) -> Result<Value> {
    let micros = i128::from(timestamp) + i128::from(UNIX_OFFSET);
    if micros < i128::from(i64::MAX) {
        return scaled_part(micros, 6, float, true);
    }
    // At the i64 limit PostgreSQL converts before adding the offset for
    // date_part. EXTRACT uses decimal division before rounding to scale six.
    if float {
        let micros = timestamp as f64 + UNIX_OFFSET as f64;
        return Ok(Value::Float8(Float8::new(micros / SECOND as f64)));
    }
    let mut seconds = numeric::input(&micros.to_string())?.divide_integer(SECOND)?;
    seconds.round_scale(6);
    Ok(Value::Numeric(seconds))
}

fn julian(day: i32, micros: i64, float: bool) -> Result<Value> {
    let julian = i64::from(day) + super::timestamp::date_to_julian(2000, 1, 1);
    if float {
        let seconds = (micros / SECOND) as f64 + (micros % SECOND) as f64 / SECOND as f64;
        return Ok(Value::Float8(Float8::new(
            julian as f64 + seconds / 86_400.0,
        )));
    }
    let fraction = numeric::input(&micros.to_string())?.divide_integer(DAY)?;
    Ok(Value::Numeric(
        numeric::input(&julian.to_string())?.combine(fraction, false)?,
    ))
}
