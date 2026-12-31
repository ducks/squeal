//! Calendar construction, truncation and timestamp bins.
use super::*;
use crate::sql::{clock_types, date, float8, timestamp, timestamptz};

const DAY: i64 = 86_400_000_000;
const EPOCH: i64 = 2_451_545;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Function {
    Epoch,
    Parse,
    MakeDate,
    MakeInterval,
    MakeTime,
    MakeTimestamp,
    MakeTimestamptz,
    Bin,
    Shift { subtract: bool },
    Truncate,
    IntervalTruncate,
}

pub(super) fn bind(
    name: &str,
    args: Vec<Bound>,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    use Type::*;
    let invalid =
        || SqlError::new("42883", format!("unsupported function signature: {name}")).at(position);
    let can_cast_to_instant =
        |ty: Type| matches!(ty, Unknown | Date | Timestamp(_) | Timestamptz(_));
    let (function, ty, targets): (_, _, &[Type]) = match (name, args.as_slice()) {
        ("make_interval", [_, _, _, _, _, _, _]) => (
            Function::MakeInterval,
            clock_types::INTERVAL,
            &[Int4, Int4, Int4, Int4, Int4, Int4, Float8],
        ),
        ("to_timestamp", [_, _]) => (Function::Parse, Timestamptz(None), &[Text, Text]),
        ("to_timestamp", [_]) => (Function::Epoch, Timestamptz(None), &[Float8]),
        ("make_date", [_, _, _]) => (Function::MakeDate, Date, &[Int4; 3]),
        ("make_timestamp", [_, _, _, _, _, _]) => (
            Function::MakeTimestamp,
            Timestamp(None),
            &[Int4, Int4, Int4, Int4, Int4, Float8],
        ),
        ("make_timestamptz", [_, _, _, _, _, _]) => (
            Function::MakeTimestamptz,
            Timestamptz(None),
            &[Int4, Int4, Int4, Int4, Int4, Float8],
        ),
        ("make_timestamptz", [_, _, _, _, _, _, _]) => (
            Function::MakeTimestamptz,
            Timestamptz(None),
            &[Int4, Int4, Int4, Int4, Int4, Float8, Text],
        ),
        ("date_add" | "date_subtract", [value, step, zone @ ..])
            if can_cast_to_instant(value.ty)
                && matches!(
                    step.ty.base_type(),
                    Unknown | Scalar(super::Scalar::Interval)
                )
                && zone.len() <= 1 =>
        {
            let targets = &[Timestamptz(None), clock_types::INTERVAL, Text];
            (
                Function::Shift {
                    subtract: name == "date_subtract",
                },
                Timestamptz(None),
                &targets[..args.len()],
            )
        }
        ("date_bin", [stride, source, origin])
            if matches!(stride.ty, Unknown | Scalar(super::Scalar::Interval))
                && can_cast_to_instant(source.ty)
                && can_cast_to_instant(origin.ty) =>
        {
            let types = [source.ty, origin.ty];
            if types.iter().any(|t| matches!(t, Timestamptz(_)))
                || !types.iter().any(|t| matches!(t, Timestamp(_)))
            {
                (
                    Function::Bin,
                    Timestamptz(None),
                    &[clock_types::INTERVAL, Timestamptz(None), Timestamptz(None)],
                )
            } else {
                (
                    Function::Bin,
                    Timestamp(None),
                    &[clock_types::INTERVAL, Timestamp(None), Timestamp(None)],
                )
            }
        }
        ("make_time", [_, _, _]) => (
            Function::MakeTime,
            Type::Scalar(super::Scalar::Time),
            &[Int4, Int4, Float8],
        ),
        ("date_trunc", [_, value]) if value.ty.base_type() == clock_types::INTERVAL => (
            Function::IntervalTruncate,
            clock_types::INTERVAL,
            &[Text, clock_types::INTERVAL],
        ),
        ("date_trunc", [_, value]) if matches!(value.ty, Timestamp(_)) => (
            Function::Truncate,
            Timestamp(None),
            &[Text, Timestamp(None)],
        ),
        ("date_trunc", [_, value, _]) if can_cast_to_instant(value.ty) => (
            Function::Truncate,
            Timestamptz(None),
            &[Text, Timestamptz(None), Text],
        ),
        ("date_trunc", [field, value])
            if value.ty == Unknown && matches!(field.ty, Unknown | Text | Varchar(_) | Name) =>
        {
            let message = format!(
                "function date_trunc({}, unknown) is not unique",
                field.ty.display_name()
            );
            return Err(SqlError::new("42725",message)
                .hint("Could not choose a best candidate function. You might need to add explicit type casts.")
                .at(position));
        }
        ("date_trunc", [_, value]) if matches!(value.ty, Date | Timestamptz(_)) => (
            Function::Truncate,
            Timestamptz(None),
            &[Text, Timestamptz(None)],
        ),
        _ => return Err(invalid()),
    };
    let args = args
        .into_iter()
        .zip(targets)
        .map(|(arg, &target)| {
            let valid = match target {
                Int4 => matches!(arg.ty, Unknown | Int2 | Int4),
                Float8 => {
                    arg.ty.is_numeric()
                        || matches!(arg.ty, Unknown | Int2 | Int4 | Int8 | Float4 | Float8)
                }
                Text => matches!(arg.ty, Unknown | Text | Name | Varchar(_)),
                _ => true,
            };
            if !valid {
                return Err(invalid());
            }
            bind::coerce_with_context(arg, target, context)
        })
        .collect::<Result<_>>()?;
    Ok(Bound {
        kind: Kind::Zone(Operation::Calendar(function), args),
        ty,
        label: name.into(),
    })
}

fn calendar_days(year: i64, month: i64, day: i64, timestamp: bool) -> Result<i64> {
    let invalid = |y| {
        SqlError::new(
            "22008",
            format!("date field value out of range: {y}-{month:02}-{day:02}"),
        )
    };
    if year == 0 || year == i64::from(i32::MIN) {
        return Err(invalid(year));
    }
    // SQL has no year zero. Astronomical year zero is 1 BC.
    let input_year = year;
    let year = if year < 0 { year + 1 } else { year };
    let display_year = if timestamp { input_year } else { year };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return Err(invalid(display_year)),
    };
    if !(1..=last).contains(&day) {
        return Err(invalid(display_year));
    }
    let days = timestamp::date_to_julian(year, month, day) - EPOCH;
    let valid = if timestamp {
        ((-4713, 11)..(5874898, 6)).contains(&(year, month))
    } else {
        (i64::from(date::MIN)..i64::from(date::END)).contains(&days)
    };
    if !valid {
        return Err(SqlError::new(
            "22008",
            format!("date out of range: {display_year}-{month:02}-{day:02}"),
        ));
    }
    Ok(days)
}

fn clock_micros(hour: i64, minute: i64, second: float8::Float8) -> Result<i64> {
    let invalid = || {
        // PostgreSQL reports seconds with six significant digits.
        let seconds = float8::render(second, -9);
        SqlError::new(
            "22008",
            format!("time field value out of range: {hour}:{minute:02}:{seconds:0>2}"),
        )
    };
    let micros = (second.get() * 1_000_000.0).round_ties_even();
    if !(0..=24).contains(&hour)
        || !(0..60).contains(&minute)
        || !(0.0..=60_000_000.0).contains(&micros)
    {
        return Err(invalid());
    }
    let time = (hour * 60 + minute) * 60_000_000 + micros as i64;
    if time > DAY {
        return Err(invalid());
    }
    Ok(time)
}

fn make_timestamp(y: i64, m: i64, d: i64, h: i64, min: i64, s: float8::Float8) -> Result<i64> {
    let days = calendar_days(y, m, d, true)?;
    let time = clock_micros(h, min, s)?;
    days.checked_mul(DAY)
        .and_then(|day| day.checked_add(time))
        .filter(|v| (timestamp::MIN_TIMESTAMP..timestamp::END_TIMESTAMP).contains(v))
        .ok_or_else(|| {
            let sec = float8::render(s, -9);
            SqlError::new(
                "22008",
                format!("timestamp out of range: {y}-{m:02}-{d:02} {h}:{min:02}:{sec:0>2}"),
            )
        })
}

fn timestamp_range() -> SqlError {
    SqlError::new("22008", "timestamp out of range")
}

fn bin(stride: &str, source: i64, origin: i64) -> Result<i64> {
    if matches!(source, i64::MIN | i64::MAX) {
        return Ok(source);
    }
    if matches!(origin, i64::MIN | i64::MAX) {
        return Err(SqlError::new("22008", "origin out of range"));
    }
    if stride.ends_with("infinity") {
        return Err(SqlError::new(
            "22008",
            "timestamps cannot be binned into infinite intervals",
        ));
    }
    let (months, days, time) = clock_types::interval_parts(stride)?;
    if months != 0 {
        return Err(SqlError::new(
            "0A000",
            "timestamps cannot be binned into intervals containing months or years",
        ));
    }
    let overflow = || SqlError::new("22008", "interval out of range");
    let width = i64::from(days)
        .checked_mul(DAY)
        .and_then(|v| v.checked_add(time))
        .ok_or_else(overflow)?;
    if width <= 0 {
        return Err(SqlError::new("22008", "stride must be greater than zero"));
    }
    let distance = source.checked_sub(origin).ok_or_else(overflow)?;
    // A positive remainder rounds towards the earlier boundary, even if
    // the source precedes the origin. Exact multiples stay unchanged.
    source
        .checked_sub(distance.rem_euclid(width))
        .filter(|v| (timestamp::MIN_TIMESTAMP..timestamp::END_TIMESTAMP).contains(v))
        .ok_or_else(timestamp_range)
}

enum Period {
    Clock(i64),
    Week,
    Months(i64),
    Years(i64, i64),
}

fn period(field: &str, ty: Type) -> Result<Period> {
    let lower = field.to_ascii_lowercase();
    let field = lower.as_str();
    Ok(match clock_types::unit(field).unwrap_or(field) {
        "us" => Period::Clock(1),
        "ms" => Period::Clock(1_000),
        "sec" => Period::Clock(1_000_000),
        "min" => Period::Clock(60_000_000),
        "hour" => Period::Clock(3_600_000_000),
        "day" => Period::Clock(DAY),
        "week" => Period::Week,
        "mon" => Period::Months(1),
        "quarter" | "qtr" => Period::Months(3),
        "year" => Period::Years(1, 1),
        "decade" | "decades" | "dec" | "decs" => Period::Years(10, 0),
        "century" | "centuries" | "cent" | "c" => Period::Years(100, 1),
        "millennium" | "millennia" | "mil" | "mils" => Period::Years(1000, 1),
        _ => {
            let (code, reason) = if matches!(
                field,
                "timezone" | "timezone_h" | "timezone_m" | "timezone_hour" | "timezone_minute"
            ) {
                ("0A000", "not supported")
            } else {
                ("22023", "not recognized")
            };
            return Err(SqlError::new(
                code,
                format!("unit \"{field}\" {reason} for type {}", ty.display_name()),
            ));
        }
    })
}

fn truncate(field: &str, value: i64, zone: Option<TimeZone>) -> Result<i64> {
    let ty = if zone.is_some() {
        Type::Timestamptz(None)
    } else {
        Type::Timestamp(None)
    };
    let period = period(field, ty)?;
    if matches!(value, i64::MIN | i64::MAX) {
        return Ok(value);
    }
    let local = if let Some(zone) = zone {
        // The intermediate local date may lie outside the unzoned input
        // range even when the truncated instant fits in UTC.
        value
            .checked_add(i64::from(zone.offset(value)?.0) * 1_000_000)
            .ok_or_else(timestamp_range)?
    } else {
        value
    };
    let julian = local.div_euclid(DAY) + EPOCH;
    let boundary = match period {
        Period::Clock(step) if step < DAY => {
            // Preserve the original offset inside repeated local hours.
            let start = value
                .checked_sub(local.rem_euclid(step))
                .ok_or_else(timestamp_range)?;
            if zone.is_some() {
                timestamptz::validate_input(start)?;
            }
            return Ok(start);
        }
        Period::Clock(_) => julian,
        Period::Week => julian - julian.rem_euclid(7),
        Period::Months(width) => {
            let (year, month, _) = timestamp::julian_to_date(julian);
            timestamp::date_to_julian(year, (month - 1) / width * width + 1, 1)
        }
        Period::Years(width, origin) => {
            let (year, _, _) = timestamp::julian_to_date(julian);
            // Centuries and millennia start in year one, decades in year zero.
            let start = (year - origin).div_euclid(width) * width + origin;
            timestamp::date_to_julian(start, 1, 1)
        }
    };
    let start = (boundary - EPOCH)
        .checked_mul(DAY)
        .ok_or_else(timestamp_range)?;
    if let Some(zone) = zone {
        timestamptz::from_timestamp(start, zone)
    } else if timestamp::valid_input(start) {
        Ok(start)
    } else {
        Err(timestamp_range())
    }
}

pub(super) fn evaluate(
    function: Function,
    args: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    use Value::*;
    match (function, args) {
        (
            Function::MakeInterval,
            [
                Integer(y),
                Integer(m),
                Integer(w),
                Integer(d),
                Integer(h),
                Integer(min),
                Float8(s),
            ],
        ) => clock_types::make_interval([*y, *m, *w, *d, *h, *min], s.get()),
        (Function::Parse, [Text(input), Text(mask)]) => {
            crate::sql::identifiers::parse_datetime(input, mask, context, false)
        }
        (Function::Epoch, [Float8(input)]) => {
            let seconds = input.get();
            if seconds.is_nan() {
                return Err(SqlError::new("22008", "timestamp cannot be NaN"));
            }
            if seconds.is_infinite() {
                return Ok(Timestamptz(if seconds.is_sign_negative() {
                    i64::MIN
                } else {
                    i64::MAX
                }));
            }
            let micros = ((seconds - 946_684_800.0) * 1_000_000.0).round_ties_even() as i64;
            if !(timestamp::MIN_TIMESTAMP..timestamp::END_TIMESTAMP).contains(&micros) {
                return Err(SqlError::new(
                    "22008",
                    format!("timestamp out of range: \"{}\"", float8::render(*input, -9)),
                ));
            }
            Ok(Timestamptz(micros))
        }
        (Function::MakeDate, [Integer(y), Integer(m), Integer(d)]) => {
            Ok(Date(calendar_days(*y, *m, *d, false)? as i32))
        }
        (Function::MakeTime, [Integer(h), Integer(m), Float8(s)]) => Ok(Scalar(
            super::Scalar::Time,
            clock_types::format_clock(clock_micros(*h, *m, *s)?.into()),
        )),
        (
            Function::MakeTimestamp | Function::MakeTimestamptz,
            [
                Integer(y),
                Integer(m),
                Integer(d),
                Integer(h),
                Integer(min),
                Float8(s),
                zone @ ..,
            ],
        ) => {
            let local = make_timestamp(*y, *m, *d, *h, *min, *s)?;
            if function == Function::MakeTimestamp {
                return Ok(Timestamp(local));
            }
            super::constructor::instant(local, zone, context).map(Timestamptz)
        }
        (
            Function::Bin,
            [
                Scalar(super::Scalar::Interval, stride),
                Timestamp(source),
                Timestamp(origin),
            ],
        ) => Ok(Timestamp(bin(stride, *source, *origin)?)),
        (Function::Shift { subtract }, [source, step, zone @ ..]) => {
            let zone = super::optional_zone(zone.first(), context)?;
            clock_types::apply_interval(source.clone(), step.clone(), subtract, zone)
        }
        (Function::IntervalTruncate, [Text(field), Scalar(super::Scalar::Interval, text)]) => {
            clock_types::truncate_interval(field, text)
        }
        (
            Function::Bin,
            [
                Scalar(super::Scalar::Interval, stride),
                Timestamptz(source),
                Timestamptz(origin),
            ],
        ) => Ok(Timestamptz(bin(stride, *source, *origin)?)),
        (Function::Truncate, [Text(field), Timestamptz(value), Text(name)]) => {
            let zone = super::timestamp::calendar_zone(name, context)?;
            Ok(Timestamptz(truncate(field, *value, Some(zone))?))
        }
        (Function::Truncate, [Text(field), Timestamp(value)]) => {
            Ok(Timestamp(truncate(field, *value, None)?))
        }
        (Function::Truncate, [Text(field), Timestamptz(value)]) => Ok(Timestamptz(truncate(
            field,
            *value,
            Some(context.timezone),
        )?)),
        _ => Err(SqlError::new("XX000", "invalid calendar operands")),
    }
}
