//! Calendar construction and long-period truncation.
use super::*;
use crate::sql::{clock_types, date, float8, timestamp, timestamptz};

const DAY: i64 = 86_400_000_000;
const EPOCH: i64 = 2_451_545;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Function {
    MakeDate,
    MakeTime,
    Truncate,
}

pub(super) fn bind(name: &str, args: Vec<Bound>, position: usize) -> Result<Bound> {
    use Type::*;
    let invalid =
        || SqlError::new("42883", format!("unsupported function signature: {name}")).at(position);
    let (function, ty, targets): (_, _, &[Type]) = match (name, args.as_slice()) {
        ("make_date", [_, _, _]) => (Function::MakeDate, Date, &[Int4; 3]),
        ("make_time", [_, _, _]) => (
            Function::MakeTime,
            Type::Scalar(super::Scalar::Time),
            &[Int4, Int4, Float8],
        ),
        ("date_trunc", [_, value]) if matches!(value.ty, Timestamp(_)) => (
            Function::Truncate,
            Timestamp(None),
            &[Text, Timestamp(None)],
        ),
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
            bind::coerce(arg, target)
        })
        .collect::<Result<_>>()?;
    Ok(Bound {
        kind: Kind::Zone(Operation::Calendar(function), args),
        ty,
        label: name.into(),
    })
}

fn make_date(year: i64, month: i64, day: i64) -> Result<Value> {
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
    let year = if year < 0 { year + 1 } else { year };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return Err(invalid(year)),
    };
    if !(1..=last).contains(&day) {
        return Err(invalid(year));
    }
    let days = timestamp::date_to_julian(year, month, day) - EPOCH;
    if !(i64::from(date::MIN)..i64::from(date::END)).contains(&days) {
        return Err(SqlError::new(
            "22008",
            format!("date out of range: {year}-{month:02}-{day:02}"),
        ));
    }
    Ok(Value::Date(days as i32))
}

fn make_time(hour: i64, minute: i64, second: float8::Float8) -> Result<Value> {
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
    Ok(Value::Scalar(
        Scalar::Time,
        clock_types::format_clock(time.into()),
    ))
}

fn truncate(field: &str, local: i64) -> Result<i64> {
    let (width, origin) = match field.to_ascii_lowercase().as_str() {
        "decade" | "decades" | "dec" | "decs" => (10, 0),
        "century" | "centuries" | "cent" | "c" => (100, 1),
        "millennium" | "millennia" | "mil" | "mils" => (1000, 1),
        _ => return Err(SqlError::new("0A000", "unsupported date_trunc field")),
    };
    if matches!(local, i64::MIN | i64::MAX) {
        return Ok(local);
    }
    let (year, _, _) = timestamp::julian_to_date(local.div_euclid(DAY) + EPOCH);
    // Centuries and millennia start in year one, decades in year zero.
    let start = (year - origin).div_euclid(width) * width + origin;
    (timestamp::date_to_julian(start, 1, 1) - EPOCH)
        .checked_mul(DAY)
        .filter(|&v| timestamp::valid_input(v))
        .ok_or_else(|| SqlError::new("22008", "timestamp out of range"))
}

pub(super) fn evaluate(function: Function, args: &[Value], zone: TimeZone) -> Result<Value> {
    use Value::*;
    match (function, args) {
        (Function::MakeDate, [Integer(y), Integer(m), Integer(d)]) => make_date(*y, *m, *d),
        (Function::MakeTime, [Integer(h), Integer(m), Float8(s)]) => make_time(*h, *m, *s),
        (Function::Truncate, [Text(field), Timestamp(value)]) => {
            Ok(Timestamp(truncate(field, *value)?))
        }
        (Function::Truncate, [Text(field), Timestamptz(value)]) => {
            let local = timestamptz::to_timestamp(*value, zone)?;
            Ok(Timestamptz(timestamptz::from_timestamp(
                truncate(field, local)?,
                zone,
            )?))
        }
        _ => Err(SqlError::new("XX000", "invalid calendar operands")),
    }
}
