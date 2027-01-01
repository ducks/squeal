use super::types::*;
mod fields;
pub use fields::Order;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Style {
    #[default]
    Iso,
    Postgres(Order),
    Sql(Order),
    German,
}

impl Style {
    pub(super) fn calendar(self, year: i64, month: i64, day: i64) -> String {
        match self {
            Self::Iso => format!("{year:04}-{month:02}-{day:02}"),
            Self::Postgres(Order::Dmy) => format!("{day:02}-{month:02}-{year:04}"),
            Self::Postgres(_) => format!("{month:02}-{day:02}-{year:04}"),
            Self::Sql(Order::Dmy) => format!("{day:02}/{month:02}/{year:04}"),
            Self::Sql(_) => format!("{month:02}/{day:02}/{year:04}"),
            Self::German => format!("{day:02}.{month:02}.{year:04}"),
        }
    }
}

const EPOCH: i64 = 2_451_545;
const DAY: i64 = 86_400_000_000;
pub const MIN: i32 = -2_451_545;
pub const END: i32 = 2_145_031_949;

pub fn valid(value: i32) -> bool {
    value == i32::MIN || value == i32::MAX || (MIN..END).contains(&value)
}

pub(super) fn shift_days(day: i32, offset: i64) -> Result<i32> {
    if matches!(day, i32::MIN | i32::MAX) {
        return Ok(day);
    }
    i64::from(day)
        .checked_add(offset)
        .and_then(|d| i32::try_from(d).ok())
        .filter(|d| (MIN..END).contains(d))
        .ok_or_else(|| SqlError::new("22008", "date out of range"))
}

pub fn input(original: &str) -> Result<i32> {
    input_with_context(original, EvaluationContext::default())
}

pub fn input_with_context(original: &str, context: EvaluationContext) -> Result<i32> {
    decode_day(original, context, MIN)
}

/// A local day immediately before Julian day zero can still map into
/// the finite UTC domain. This intermediate day is never a stored date.
pub(super) fn zoned_input_day(original: &str, context: EvaluationContext) -> Result<i32> {
    decode_day(original, context, MIN - 1)
}

fn decode_day(original: &str, context: EvaluationContext, first_day: i32) -> Result<i32> {
    let space = |c| matches!(c, ' ' | '\t'..='\r');
    let mut text = original.trim_matches(space);
    match text.to_ascii_lowercase().as_str() {
        "infinity" | "+infinity" => return Ok(i32::MAX),
        "-infinity" => return Ok(i32::MIN),
        "epoch" => return Ok(-10957),
        keyword @ ("now" | "today" | "tomorrow" | "yesterday") => {
            let now = context
                .transaction_timestamp
                .ok_or_else(|| SqlError::new("0A000", "relative date requires transaction time"))?;
            let day = from_timestamp(super::timestamptz::to_timestamp(now, context.timezone)?);
            return Ok(day
                + match keyword {
                    "tomorrow" => 1,
                    "yesterday" => -1,
                    _ => 0,
                });
        }
        _ => {}
    }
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
    let range = || SqlError::new("22008", format!("date out of range: \"{original}\""));
    if text.is_empty() || text.contains('\0') {
        return Err(syntax());
    }
    let mut bc = false;
    if let Some((prefix, suffix)) = text.rsplit_once(space) {
        if suffix.eq_ignore_ascii_case("bc") || suffix.eq_ignore_ascii_case("ad") {
            bc = suffix.eq_ignore_ascii_case("bc");
            text = prefix.trim_end_matches(space);
        }
    }
    if let Some(at) = text.find(|c| space(c) || c == 'T' || c == 't') {
        let time = text[at + 1..].trim_matches(space);
        if time.contains(':') {
            super::timestamp::parse_time(Some(time), syntax, field)?;
            text = &text[..at];
        }
    }
    let (year, month, day) = fields::decode(text, original, context.date_order, bc)?;
    if year == 0 {
        return Err(field());
    }
    let year = if bc { 1 - year } else { year };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err(field().hint("Perhaps you need a different \"DateStyle\" setting."));
    }
    if !(-4713..=5874897).contains(&year) {
        return Err(range());
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day > days[(month - 1) as usize] {
        return Err(field());
    }
    let value = super::timestamp::date_to_julian(year, month, day) - EPOCH;
    if !(i64::from(first_day)..END as i64).contains(&value) {
        return Err(range());
    }
    Ok(value as i32)
}

pub fn output(value: i32, style: Style) -> String {
    if value == i32::MIN {
        return "-infinity".into();
    }
    if value == i32::MAX {
        return "infinity".into();
    }
    let (year, month, day) = super::timestamp::julian_to_date(value as i64 + EPOCH);
    let display_year = if year <= 0 { 1 - year } else { year };
    let mut text = style.calendar(display_year, month, day);
    if year <= 0 {
        text.push_str(" BC");
    }
    text
}

pub fn to_timestamp(value: i32) -> Result<i64> {
    if value == i32::MIN {
        return Ok(i64::MIN);
    }
    if value == i32::MAX {
        return Ok(i64::MAX);
    }
    let timestamp = (value as i64)
        .checked_mul(DAY)
        .filter(|value| super::timestamp::valid_input(*value))
        .ok_or_else(|| SqlError::new("22008", "date out of range for timestamp"))?;
    Ok(timestamp)
}

pub fn from_timestamp(value: i64) -> i32 {
    if value == i64::MIN {
        return i32::MIN;
    }
    if value == i64::MAX {
        return i32::MAX;
    }
    value.div_euclid(DAY) as i32
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if source != Type::Date && target != Type::Date {
        return Ok(());
    }
    if matches!(
        (source, target),
        (
            Type::Date,
            Type::Date | Type::Timestamp(_) | Type::Text | Type::Name
        ) | (
            Type::Unknown | Type::Timestamp(_) | Type::Text | Type::Name,
            Type::Date
        )
    ) {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!(
            "cannot cast type {} to {}",
            source.display_name(),
            target.display_name()
        ),
    ))
}

pub(super) enum DateField {
    Year,
    Month,
    Day,
    Quarter,
    Decade,
    Century,
    Millennium,
    IsoYear,
    Week,
    Dow,
    IsoDow,
    Doy,
    Julian,
    Epoch,
    Hour,
    Minute,
    Second,
    Millisecond,
    Microsecond,
    Timezone,
    TimezoneHour,
    TimezoneMinute,
}

pub(super) fn date_field(field: &str, ty: Type, infinite: bool) -> Result<DateField> {
    use DateField::*;
    // PostgreSQL folds unit names like identifiers and compares up to TOKMAXLEN bytes.
    let mut end = field.len().min(63);
    while !field.is_char_boundary(end) {
        end -= 1;
    }
    let field = field[..end].to_ascii_lowercase();
    let time_zone =
        matches!(ty, Type::Timestamptz(_)) || (infinite && matches!(ty, Type::Timestamp(_)));
    let date = ty == Type::Date;
    let ty = ty.display_name();
    let unsupported = || {
        SqlError::new(
            "0A000",
            format!("unit \"{field}\" not supported for type {ty}"),
        )
    };
    let unit = match field.get(..10).unwrap_or(&field) {
        "year" | "years" | "y" | "yr" | "yrs" => Year,
        "month" | "months" | "mon" | "mons" => Month,
        "day" | "days" | "d" => Day,
        "quarter" | "qtr" => Quarter,
        "decade" | "decades" | "dec" | "decs" => Decade,
        "century" | "centuries" | "cent" | "c" => Century,
        "millennium" | "millennia" | "mil" | "mils" => Millennium,
        "isoyear" => IsoYear,
        "week" | "weeks" | "w" => Week,
        "dow" => Dow,
        "isodow" => IsoDow,
        "doy" => Doy,
        "j" | "jd" | "julian" => Julian,
        "epoch" => Epoch,
        "microsecon" | "us" | "usec" | "usecs" | "usecond" | "useconds" => Microsecond,
        "millisecon" | "ms" | "msec" | "msecs" | "msecond" | "mseconds" => Millisecond,
        "second" | "seconds" | "s" | "sec" | "secs" => Second,
        "minute" | "minutes" | "m" | "mm" | "min" | "mins" => Minute,
        "hour" | "hours" | "h" | "hr" | "hrs" => Hour,
        "timezone" if time_zone => Timezone,
        "timezone_h" if time_zone => TimezoneHour,
        "timezone_m" if time_zone => TimezoneMinute,
        "timezone" | "timezone_m" | "timezone_h" | "now" | "today" | "tomorrow" | "yesterday"
        | "allballs" | "infinity" | "+infinity" | "-infinity" => return Err(unsupported()),
        _ => {
            return Err(SqlError::new(
                "22023",
                format!("unit \"{field}\" not recognized for type {ty}"),
            ));
        }
    };
    if date && matches!(unit, Hour | Minute | Second | Millisecond | Microsecond) {
        return Err(unsupported());
    }
    Ok(unit)
}

pub(super) fn part(field: &str, date: i32, float: bool) -> Result<Value> {
    // date_part(text, date) casts to a midnight timestamp before extraction.
    if float {
        return super::timestamp_fields::part(field, to_timestamp(date)?, true, None);
    }
    calendar_part(
        date_field(field, Type::Date, matches!(date, i32::MAX | i32::MIN))?,
        date,
        false,
    )
}

pub(super) fn calendar_part(unit: DateField, date: i32, float: bool) -> Result<Value> {
    use super::float8::Float8;
    use super::timestamp::{date_to_julian, julian_to_date};
    use DateField::*;

    let infinite = matches!(date, i32::MAX | i32::MIN);
    if infinite {
        return match unit {
            Day | Month | Quarter | Week | Dow | IsoDow | Doy | Hour | Minute | Second
            | Millisecond | Microsecond | Timezone | TimezoneHour | TimezoneMinute => {
                Ok(Value::Null)
            }
            Year | Decade | Century | Millennium | Julian | IsoYear | Epoch => {
                let negative = date == i32::MIN;
                if float {
                    Ok(Value::Float8(Float8::new(if negative {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    })))
                } else {
                    Ok(Value::Numeric(super::numeric::input(if negative {
                        "-Infinity"
                    } else {
                        "Infinity"
                    })?))
                }
            }
        };
    }
    let julian = i64::from(date) + EPOCH;
    let (year, month, day) = julian_to_date(julian);
    // Astronomical year zero is 1 BC. Centuries and millennia also omit zero.
    let historical = |year: i64| if year <= 0 { year - 1 } else { year };
    let period = |size: i64| {
        if year > 0 {
            (year - 1) / size + 1
        } else {
            year / size - 1
        }
    };
    let n = match unit {
        Year => historical(year),
        Month => month,
        Day => day,
        Quarter => (month - 1) / 3 + 1,
        Decade => year.div_euclid(10),
        Century => period(100),
        Millennium => period(1000),
        IsoYear | Week => {
            // Each ISO week belongs to the year containing its Thursday.
            let thursday = julian + 3 - julian.rem_euclid(7);
            let iso_year = julian_to_date(thursday).0;
            if matches!(unit, IsoYear) {
                historical(iso_year)
            } else {
                (thursday - date_to_julian(iso_year, 1, 1)) / 7 + 1
            }
        }
        Dow => (julian + 1) % 7,
        IsoDow => julian.rem_euclid(7) + 1,
        Doy => julian - date_to_julian(year, 1, 1) + 1,
        Julian => julian,
        Epoch => (julian - date_to_julian(1970, 1, 1)) * 86_400,
        Hour | Minute | Second | Millisecond | Microsecond | Timezone | TimezoneHour
        | TimezoneMinute => {
            return Err(SqlError::new(
                "XX000",
                "unexpected clock field in date extraction",
            ));
        }
    };
    if float {
        Ok(Value::Float8(Float8::new(n as f64)))
    } else {
        Ok(Value::Numeric(super::numeric::input(&n.to_string())?))
    }
}

pub(super) fn month_name(date: i32, mask: &str) -> Result<Value> {
    if matches!(date, i32::MAX | i32::MIN) {
        return Ok(Value::Null);
    }
    let (_, month, _) = super::timestamp::julian_to_date(i64::from(date) + EPOCH);
    let name = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ][month as usize - 1];
    Ok(Value::Text(match mask {
        "Mon" => name.into(),
        "MON" => name.to_ascii_uppercase(),
        "mon" => name.to_ascii_lowercase(),
        _ => return Err(SqlError::new("0A000", "unsupported date format")),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn date_range_and_negative_timestamp_floor_are_independent() {
        assert_eq!(input("4714-11-24 BC").unwrap(), MIN);
        assert_eq!(input("5874897-12-31").unwrap(), END - 1);
        assert_eq!(output(MIN, Style::Iso), "4714-11-24 BC");
        assert_eq!(output(END - 1, Style::Iso), "5874897-12-31");
        assert_eq!(from_timestamp(-1), -1);
        assert_eq!(from_timestamp(-DAY), -1);
        assert_eq!(from_timestamp(-DAY - 1), -2);
        assert_eq!(to_timestamp(END - 1).unwrap_err().code, "22008");
        assert_eq!(to_timestamp(i32::MAX).unwrap(), i64::MAX);
        assert_eq!(
            input("2026-12-05 12:00:00").unwrap(),
            input("2026-12-05").unwrap()
        );
        for text in ["2026/12/05", "December 5, 2026"] {
            assert_eq!(input(text).unwrap(), input("2026-12-05").unwrap());
        }
        for text in ["today", "2026-12-05 12:00:00 UTC"] {
            assert_eq!(input(text).unwrap_err().code, "0A000");
        }
        let mut catalog = crate::sql::Catalog::default();
        for sql in [
            "SELECT pg_input_is_valid('today', 'date')",
            "SELECT * FROM pg_input_error_info('today', 'date')",
        ] {
            assert_eq!(
                crate::sql::run(sql, &mut catalog).err().unwrap().code,
                "0A000"
            );
        }
    }
}
