use super::*;
use crate::sql::{date, timestamptz, timezone::TimeZone};

pub(in crate::sql) fn interval_time(value: Value, precision: i32) -> Result<Value> {
    let Value::Scalar(Kind::Interval, text) = value else {
        return Ok(Value::Null);
    };
    if text.ends_with("infinity") {
        return Err(SqlError::new(
            "22008",
            "cannot convert infinite interval to time",
        ));
    }
    let us = Interval::read(&text)?.micros.rem_euclid(DAY);
    Ok(Value::Scalar(
        Kind::Time,
        format_clock(rounded(us, precision)?),
    ))
}

pub(in crate::sql) fn apply_interval(
    a: Value,
    b: Value,
    subtract: bool,
    zone: TimeZone,
) -> Result<Value> {
    let (input, duration) = match (a, b) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (v, Value::Scalar(Kind::Interval, t)) | (Value::Scalar(Kind::Interval, t), v) => (v, t),
        _ => return Err(SqlError::new("XX000", "invalid interval operand")),
    };
    // Clock arithmetic ignores months and days, preserving any explicit offset.
    if matches!(input, Value::Scalar(Kind::Time, _) | Value::Timetz(_)) {
        if duration.ends_with("infinity") {
            return Err(SqlError::new(
                "22008",
                if subtract {
                    "cannot subtract infinite interval from time"
                } else {
                    "cannot add infinite interval to time"
                },
            ));
        }
        let us = Interval::read(&duration)?.micros;
        let adjust = |t: i128| (t + if subtract { -us } else { us }).rem_euclid(DAY);
        return Ok(match input {
            Value::Timetz(mut t) => {
                t.micros = adjust(t.micros.into()) as i64;
                Value::Timetz(t)
            }
            Value::Scalar(Kind::Time, t) => {
                Value::Scalar(Kind::Time, format_clock(adjust(clock(&t, false)?)))
            }
            _ => unreachable!(),
        });
    }
    let duration = if subtract {
        let Value::Scalar(_, text) = negate(&duration)? else {
            unreachable!()
        };
        text
    } else {
        duration
    };
    match input {
        Value::Date(d) => Ok(Value::Timestamp(shift(
            date::to_timestamp(d)?,
            &duration,
            TimeZone::Utc,
        )?)),
        Value::Timestamp(t) => Ok(Value::Timestamp(shift(t, &duration, TimeZone::Utc)?)),
        Value::Timestamptz(t) => {
            let v = shift(t, &duration, zone)?;
            timestamptz::validate_input(v)?;
            Ok(Value::Timestamptz(v))
        }
        _ => Err(SqlError::new("XX000", "invalid interval operand")),
    }
}

pub(in crate::sql) fn truncate_interval(field: &str, text: &str) -> Result<Value> {
    let field = field.to_ascii_lowercase();
    let (months, micros) = match unit(&field).unwrap_or(&field) {
        "millennium" | "millennia" | "millenniums" | "mil" | "mils" => (12000, 0),
        "century" | "centuries" | "cent" | "c" => (1200, 0),
        "decade" | "decades" | "dec" | "decs" => (120, 0),
        "year" => (12, 0),
        "quarter" => (3, 0),
        "mon" => (1, 0),
        "day" => (0, 0),
        "hour" => (0, HOUR),
        "min" => (0, MINUTE),
        "sec" => (0, SECOND),
        "ms" => (0, 1000),
        "us" => (0, 1),
        "week" | "timezone" | "timezone_hour" | "timezone_minute" => {
            let error = SqlError::new(
                "0A000",
                format!(r#"unit "{field}" not supported for type interval"#),
            );
            return Err(if unit(&field) == Some("week") {
                error.detail("Months usually have fractional weeks.")
            } else {
                error
            });
        }
        _ => {
            return Err(SqlError::new(
                "22023",
                format!(r#"unit "{field}" not recognized for type interval"#),
            ));
        }
    };
    if text.ends_with("infinity") {
        return Ok(Value::Scalar(Kind::Interval, text.into()));
    }
    let mut v = Interval::read(text)?;
    if months != 0 {
        v.months = v.months / months * months;
        v.days = 0;
    }
    v.micros = if micros == 0 {
        0
    } else {
        v.micros / micros * micros
    };
    Ok(Value::Scalar(Kind::Interval, v.postgres()))
}
