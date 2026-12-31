pub use arithmetic::Justify;
mod arithmetic;
mod calendar;
mod iso;
pub(super) use arithmetic::{IntervalAggregate, binary, make_interval, negate};
pub(super) use calendar::{apply_interval, interval_time, truncate_interval};
pub(super) mod time;
use super::discovery::Kind;
use super::types::*;

const SECOND: i128 = 1_000_000;
const MINUTE: i128 = 60 * SECOND;
const HOUR: i128 = 60 * MINUTE;
const DAY: i128 = 24 * HOUR;

fn syntax() -> SqlError {
    SqlError::new("22007", "invalid input syntax for time or interval")
}

fn overflow() -> SqlError {
    SqlError::new("22015", "interval out of range")
}

fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported time or interval format")
}

fn unsigned(text: &str) -> Result<i128> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(syntax());
    }
    text.parse::<u64>().map(i128::from).map_err(|_| overflow())
}

fn decimal(text: &str) -> Result<i128> {
    let negative = text.starts_with('-');
    let text = text.strip_prefix(['-', '+']).unwrap_or(text);
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if fraction.len() > 6 {
        return Err(unsupported());
    }
    let micros = if fraction.is_empty() {
        0
    } else {
        unsigned(fraction)? * 10_i128.pow(6 - fraction.len() as u32)
    };
    let total = unsigned(whole)? * SECOND + micros;
    Ok(if negative { -total } else { total })
}

fn fractional_micros(fraction: f64, scale: i128) -> i64 {
    let us = fraction * scale as f64;
    // PostgreSQL breaks exact half-microsecond ties toward zero on input.
    us as i64
        + if us.fract().abs() > 0.5 {
            us.signum() as i64
        } else {
            0
        }
}

fn elapsed_input(text: &str, scale: i128) -> Result<i128> {
    let magnitude = text.strip_prefix(['-', '+']).unwrap_or(text);
    let (whole, rest) = magnitude.split_once('.').unwrap_or((magnitude, ""));
    if !rest.bytes().all(|b| b.is_ascii_digit()) {
        return Err(syntax());
    }
    // Parse only the fraction as a float so large whole units remain exact.
    let fraction = if rest.is_empty() {
        0.0
    } else {
        magnitude[whole.len()..]
            .parse::<f64>()
            .map_err(|_| syntax())?
    };
    let us = unsigned(whole)? * scale + i128::from(fractional_micros(fraction, scale));
    Ok(if text.starts_with('-') { -us } else { us })
}

fn clock(text: &str, interval: bool) -> Result<i128> {
    let negative = interval && text.starts_with('-');
    let text = if interval {
        text.strip_prefix(['-', '+']).unwrap_or(text)
    } else {
        text
    };
    let mut fields = text.split(':');
    let hour = unsigned(fields.next().ok_or_else(syntax)?)?;
    let minute = unsigned(fields.next().ok_or_else(syntax)?)?;
    let seconds = fields.next().unwrap_or("0");
    if fields.next().is_some() || seconds.starts_with(['+', '-']) {
        return Err(syntax());
    }
    let second = decimal(seconds)?;
    let total = hour * HOUR + minute * MINUTE + second;
    if minute >= 60 || second / SECOND > 60 || (!interval && total > DAY) {
        return Err(SqlError::new(
            if interval { "22015" } else { "22008" },
            "date/time field value out of range",
        ));
    }
    Ok(if negative { -total } else { total })
}

fn rounded(value: i128, precision: i32) -> Result<i128> {
    match precision {
        -1 | 6 => Ok(value),
        0..=5 => {
            let scale = 10_i128.pow(6 - precision as u32);
            Ok(value.signum() * ((value.abs() + scale / 2) / scale) * scale)
        }
        _ => Err(SqlError::new("22023", "precision must be between 0 and 6")),
    }
}

fn fraction(value: i128) -> String {
    format!(".{:06}", value.abs() % SECOND)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

/// Keep calendar components separate from elapsed microseconds. Callers
/// handle infinite intervals before requesting their finite components.
pub(super) fn interval_parts(text: &str) -> Result<(i32, i32, i64)> {
    let i = Interval::read(text)?;
    Ok((
        i32::try_from(i.months).map_err(|_| overflow())?,
        i32::try_from(i.days).map_err(|_| overflow())?,
        i64::try_from(i.micros).map_err(|_| overflow())?,
    ))
}

pub(super) fn unit(text: &str) -> Option<&'static str> {
    Some(match text {
        "y" | "year" | "years" | "yr" | "yrs" => "year",
        "month" | "months" | "mon" | "mons" => "mon",
        "w" | "week" | "weeks" => "week",
        "d" | "day" | "days" => "day",
        "h" | "hr" | "hrs" | "hour" | "hours" => "hour",
        "m" | "minute" | "minutes" | "min" | "mins" => "min",
        "s" | "second" | "seconds" | "sec" | "secs" => "sec",
        "ms" | "msec" | "msecs" | "msecond" | "mseconds" | "millisecond" | "milliseconds" => "ms",
        "us" | "usec" | "usecs" | "usecond" | "useconds" | "microsecond" | "microseconds" => "us",
        _ => return None,
    })
}

pub(super) const INTERVAL: Type = Type::Scalar(Kind::Interval);

// The full int32 month and day ranges plus int64 microseconds fit in i128.
// Infinities sort strictly outside every finite combination.
pub(super) fn comparison_micros(text: &str) -> Result<i128> {
    match text {
        "-infinity" => Ok(i128::MIN),
        "infinity" => Ok(i128::MAX),
        _ => {
            let i = Interval::read(text)?;
            Ok((i.months * 30 + i.days) * DAY + i.micros)
        }
    }
}

pub(super) fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |text| comparison_micros(text).expect("canonical interval");
    key(a).cmp(&key(b))
}

pub(super) fn interval_key(text: &str) -> Result<String> {
    if text.ends_with("infinity") {
        return Ok(text.into());
    }
    Ok(comparison_micros(text)?.to_string())
}

pub(super) fn hash_micros(kind: Kind, text: &str) -> Result<i64> {
    if kind == Kind::Time {
        return Ok(clock(text, false)? as i64);
    }
    let i = Interval::read(text)?;
    Ok(((i.months * 30 + i.days) * DAY + i.micros) as i64)
}

pub(super) fn format_clock(value: i128) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let us = value.abs();
    format!(
        "{sign}{:02}:{:02}:{:02}{}",
        us / HOUR,
        us / MINUTE % 60,
        us / SECOND % 60,
        fraction(us)
    )
}

// Calendar months and days stay distinct from elapsed microseconds.
#[derive(Default)]
struct Interval {
    months: i128,
    days: i128,
    micros: i128,
}

impl Interval {
    fn read(text: &str) -> Result<Self> {
        Self::read_fields(text, 0x7fff, false)
    }

    fn read_fields(text: &str, mask: i32, standard: bool) -> Result<Self> {
        if let Some(body) = text.strip_prefix('p') {
            return iso::parse(body);
        }
        let trailing = match mask {
            0x0004 => "year",
            0x0002 | 0x0006 => "mon",
            0x0008 => "day",
            0x0400 | 0x0408 => "hour",
            0x0800 | 0x0c00 | 0x0c08 => "min",
            _ => "sec",
        };
        let mut value = Self::default();
        let mut years = 0_i128;
        let mut seen = std::collections::BTreeSet::new();
        let mut add = |n: i128, unit: &str| -> Result<()> {
            if !seen.insert(unit.to_owned()) {
                return Err(syntax());
            }
            if unit == "sec"
                && n % SECOND != 0
                && (!seen.insert("ms".into()) || !seen.insert("us".into()))
            {
                return Err(syntax());
            }
            match unit {
                "year" | "decade" | "century" | "millennium" => {
                    // PostgreSQL rounds fractional years to whole months, ties to even.
                    let scale = match unit {
                        "decade" => 10,
                        "century" => 100,
                        "millennium" => 1000,
                        _ => 1,
                    };
                    years += n / SECOND * scale;
                    let months = (n % SECOND) * 12 * scale;
                    let whole = months / SECOND;
                    let twice = (months % SECOND).abs() * 2;
                    value.months += whole;
                    if twice > SECOND || (twice == SECOND && whole % 2 != 0) {
                        value.months += months.signum();
                    }
                }
                "mon" | "week" | "day" => {
                    let days = match unit {
                        "mon" => {
                            value.months += n / SECOND;
                            (n % SECOND) * 30
                        }
                        "week" => n * 7,
                        _ => n,
                    };
                    value.days += days / SECOND;
                    value.micros += (days % SECOND) * (DAY / SECOND);
                }
                "hour" | "min" | "sec" => value.micros += n,
                "ms" | "us" => {
                    // decimal() scales the unit by 10^6. Round sub-microsecond
                    // fractions to nearest, keeping exact halves toward zero.
                    let divisor = if unit == "ms" { 1000 } else { SECOND };
                    let whole = n / divisor;
                    let twice = (n % divisor).abs() * 2;
                    value.micros += whole;
                    if twice > divisor {
                        value.micros += n.signum();
                    }
                }
                _ => return Err(syntax()),
            }
            Ok(())
        };
        {
            let (text, ago) = text
                .strip_suffix(" ago")
                .map_or((text, false), |v| (v, true));
            let text = text.strip_prefix('@').unwrap_or(text);
            let mut words = text.split_ascii_whitespace().peekable();
            if words.peek().is_none() {
                return Err(syntax());
            }
            // A single leading minus applies to every component in SQL style.
            // Any later explicit sign restores independent component signs.
            let force_negative = standard
                && text.starts_with('-')
                && !words
                    .clone()
                    .skip(1)
                    .any(|word| word.starts_with(['+', '-']));
            let signed = |n: i128| if force_negative { -n.abs() } else { n };
            let mut duration = None;
            while let Some(word) = words.next() {
                // A sign separated from a number by whitespace belongs to that number.
                let joined;
                let word = if matches!(word, "-" | "+") {
                    let number = words
                        .next()
                        .filter(|s| s.as_bytes().first().is_some_and(u8::is_ascii_digit))
                        .ok_or_else(syntax)?;
                    joined = format!("{word}{number}");
                    &joined[..]
                } else {
                    word
                };
                if let Some((first, rest)) = word.split_once(':') {
                    // A decimal before the first colon ends the unsigned number
                    // token. The following clock makes that number a day field.
                    let word = if first.contains('.')
                        && first.as_bytes().first().is_some_and(u8::is_ascii_digit)
                        && rest.contains(':')
                    {
                        add(signed(decimal(first)?), "day")?;
                        rest
                    } else {
                        word
                    };
                    if words.next().is_some() {
                        return Err(syntax());
                    }
                    duration = Some(
                        if word.matches(':').count() == 1 && (mask == 0x1800 || word.contains('.'))
                        {
                            let magnitude = word.strip_prefix(['-', '+']).unwrap_or(word);
                            let (minutes, seconds) =
                                magnitude.split_once(':').ok_or_else(syntax)?;
                            if seconds.starts_with(['+', '-']) {
                                return Err(syntax());
                            }
                            let seconds = decimal(seconds)?;
                            if seconds / SECOND > 60 {
                                return Err(overflow());
                            }
                            let micros = unsigned(minutes)? * MINUTE + seconds;
                            if word.starts_with('-') {
                                -micros
                            } else {
                                micros
                            }
                        } else {
                            clock(word, true)?
                        },
                    );
                    break;
                }
                let magnitude = word.strip_prefix(['-', '+']).unwrap_or(word);
                if let Some((years, months)) = magnitude.split_once('-') {
                    let months = unsigned(months)?;
                    if months >= 12 {
                        return Err(overflow());
                    }
                    let total = (unsigned(years)? * 12 + months) * SECOND;
                    add(
                        signed(if word.starts_with('-') { -total } else { total }),
                        "mon",
                    )?;
                    continue;
                }
                let (number, suffix) = match word.find(|c: char| c.is_ascii_alphabetic()) {
                    Some(i) => word.split_at(i),
                    None if words.peek().is_some_and(|next| next.contains(':')) => (word, "day"),
                    None if trailing == "hour"
                        && words.peek().is_some_and(|next| decimal(next).is_ok()) =>
                    {
                        (word, "day")
                    }
                    None => (word, words.next().unwrap_or(trailing)),
                };
                let field = match suffix {
                    "decade" | "decades" | "dec" | "decs" => "decade",
                    "century" | "centuries" | "cent" | "c" => "century",
                    "millennium" | "millenniums" | "millennia" | "mil" | "mils" => "millennium",
                    _ => unit(suffix).ok_or_else(syntax)?,
                };
                let n = match field {
                    "hour" => elapsed_input(number, HOUR)?,
                    "min" => elapsed_input(number, MINUTE)?,
                    "sec" => elapsed_input(number, SECOND)?,
                    _ => decimal(number)?,
                };
                add(signed(n), field)?;
            }
            if let Some(duration) = duration {
                if seen
                    .iter()
                    .any(|unit| matches!(unit.as_str(), "hour" | "min" | "sec" | "ms" | "us"))
                {
                    return Err(syntax());
                }
                value.micros += signed(duration);
            }
            if ago {
                years = -years;
                value.months = -value.months;
                value.days = -value.days;
                value.micros = -value.micros;
            }
        }
        // The year and month fields have independent input bounds.
        // Overflow when combining the two is a datetime overflow.
        i32::try_from(years).map_err(|_| overflow())?;
        i32::try_from(value.months).map_err(|_| overflow())?;
        value.months += years * 12;
        i32::try_from(value.months).map_err(|_| SqlError::new("22008", "interval out of range"))?;
        Ok(value)
    }

    fn postgres(&self) -> String {
        let mut fields = Vec::new();
        let mut previous_negative = false;
        for (n, unit) in [
            (self.months / 12, "year"),
            (self.months % 12, "mon"),
            (self.days, "day"),
        ] {
            if n != 0 {
                let sign = if previous_negative && n > 0 { "+" } else { "" };
                let plural = if n == 1 { "" } else { "s" };
                fields.push(format!("{sign}{n} {unit}{plural}"));
                previous_negative = n < 0;
            }
        }
        if self.micros != 0 || fields.is_empty() {
            let sign = if previous_negative && self.micros > 0 {
                "+"
            } else {
                ""
            };
            fields.push(format!("{sign}{}", format_clock(self.micros)));
        }
        fields.join(" ")
    }
}

pub(super) fn standard_interval(canonical: &str) -> String {
    if canonical.ends_with("infinity") {
        return canonical.to_owned();
    }
    let Interval {
        months,
        days,
        micros,
    } = Interval::read(canonical).expect("canonical interval");
    let ym = format!("{}-{}", months.abs() / 12, months.abs() % 12);
    let time = format_clock(micros.abs());
    let time = time.strip_prefix('0').unwrap_or(&time);
    let sign = |n: i128| if n < 0 { "-" } else { "+" };
    if months != 0 && (days != 0 || micros != 0) || days.signum() * micros.signum() < 0 {
        return format!("{}{ym} {days:+} {}{time}", sign(months), sign(micros));
    }
    if months == 0 && days == 0 && micros == 0 {
        return "0".into();
    }
    let prefix = if months < 0 || days < 0 || micros < 0 {
        "-"
    } else {
        ""
    };
    if months != 0 {
        format!("{prefix}{ym}")
    } else if days != 0 {
        format!("{prefix}{} {time}", days.abs())
    } else {
        format!("{prefix}{time}")
    }
}

pub(super) fn iso_interval(canonical: &str) -> String {
    if canonical.ends_with("infinity") {
        return canonical.to_owned();
    }
    let v = Interval::read(canonical).expect("canonical interval");
    let mut out = String::from("P");
    for (n, unit) in [(v.months / 12, "Y"), (v.months % 12, "M"), (v.days, "D")] {
        if n != 0 {
            out.push_str(&format!("{n}{unit}"));
        }
    }
    if v.micros != 0 {
        out.push('T');
        for (n, unit) in [(v.micros / HOUR, "H"), (v.micros / MINUTE % 60, "M")] {
            if n != 0 {
                out.push_str(&format!("{n}{unit}"));
            }
        }
        if v.micros % MINUTE != 0 {
            let sign = if v.micros < 0 { "-" } else { "" };
            out.push_str(&format!(
                "{sign}{}{}S",
                v.micros.abs() / SECOND % 60,
                fraction(v.micros)
            ));
        }
    } else if out == "P" {
        out.push_str("T0S");
    }
    out
}

pub(super) fn valid_modifier(m: i32) -> bool {
    let mask = m >> 16;
    let precision = m & 0xffff;
    matches!(
        mask,
        0x0004
            | 0x0002
            | 0x0006
            | 0x0008
            | 0x0400
            | 0x0408
            | 0x0800
            | 0x0c00
            | 0x0c08
            | 0x1000
            | 0x1800
            | 0x1c00
            | 0x1c08
            | 0x7fff
    ) && (precision == 0xffff || (mask & 0x1000 != 0 && precision <= 6))
}

pub(super) fn parse(
    kind: Kind,
    text: &str,
    typmod: i32,
    context: EvaluationContext,
) -> Result<String> {
    if text.len() > 1024 {
        return Err(SqlError::new(
            "54000",
            "time or interval input limit exceeded",
        ));
    }
    if kind == Kind::Time {
        let micros = if text.trim_ascii().eq_ignore_ascii_case("now") {
            i128::from(super::timetz::current(context)?.micros)
        } else {
            time::parse(text)?
        };
        return Ok(format_clock(rounded(micros, typmod)?));
    }
    let input_error = |err: SqlError| match err.code {
        "22007" => SqlError::new(
            "22007",
            format!("invalid input syntax for type interval: \"{text}\""),
        ),
        "22015" => SqlError::new(
            "22015",
            format!("interval field value out of range: \"{text}\""),
        ),
        _ => err,
    };
    let text = text.trim_ascii().to_ascii_lowercase();
    match kind {
        Kind::Interval => {
            match text.as_str() {
                "infinity" | "+infinity" => return Ok("infinity".into()),
                "-infinity" => return Ok(text),
                _ => {}
            }
            if typmod >= 0 && !valid_modifier(typmod) {
                return Err(unsupported());
            }
            let mask = if typmod < 0 { 0x7fff } else { typmod >> 16 };
            let mut v = Interval::read_fields(&text, mask, context.standard_interval)
                .map_err(input_error)?;
            // PostgreSQL reserves the two simultaneous component extrema for
            // infinity. A single field at its limit is still finite.
            match (
                i32::try_from(v.months),
                i32::try_from(v.days),
                i64::try_from(v.micros),
            ) {
                (Ok(i32::MIN), Ok(i32::MIN), Ok(i64::MIN)) => return Ok("-infinity".into()),
                (Ok(i32::MAX), Ok(i32::MAX), Ok(i64::MAX)) => return Ok("infinity".into()),
                (Ok(_), Ok(_), Ok(_)) => {}
                _ => return Err(input_error(overflow())),
            }
            // PostgreSQL keeps fields above the leading field but discards
            // those below the trailing field, truncating toward zero.
            match mask {
                0x0004 | 0x0002 | 0x0006 => {
                    if mask == 0x0004 {
                        v.months = v.months / 12 * 12;
                    }
                    v.days = 0;
                    v.micros = 0;
                }
                0x0008 => v.micros = 0,
                0x0400 | 0x0408 => v.micros = v.micros / HOUR * HOUR,
                0x0800 | 0x0c00 | 0x0c08 => v.micros = v.micros / MINUTE * MINUTE,
                _ => {}
            }
            let precision = typmod & 0xffff;
            if typmod >= 0 && precision != 0xffff {
                let offset = 10_i128.pow(6 - precision as u32) / 2;
                i64::try_from(v.micros + v.micros.signum() * offset)
                    .map_err(|_| SqlError::new("22008", "interval out of range"))?;
                v.micros = rounded(v.micros, precision)?;
            }
            Ok(v.postgres())
        }
        _ => unreachable!(),
    }
}

pub(super) fn shift(value: i64, interval: &str, zone: super::timezone::TimeZone) -> Result<i64> {
    if interval.ends_with("infinity") {
        let infinite = if interval.starts_with('-') {
            i64::MIN
        } else {
            i64::MAX
        };
        if value == !infinite {
            return Err(SqlError::new("22008", "timestamp out of range"));
        }
        return Ok(infinite);
    }
    shift_parts(value, interval_parts(interval)?, zone)
}

/// Apply an already decoded finite interval. Timestamp without time zone
/// uses UTC here so every day has exactly 24 wall-clock hours.
pub(super) fn shift_parts(
    mut value: i64,
    (months, days, micros): (i32, i32, i64),
    zone: super::timezone::TimeZone,
) -> Result<i64> {
    use super::timestamp::{END_TIMESTAMP, MIN_TIMESTAMP, date_to_julian, julian_to_date};
    const EPOCH: i64 = 2_451_545;
    let range = || SqlError::new("22008", "timestamp out of range");
    if matches!(value, i64::MIN | i64::MAX) {
        return Ok(value);
    }
    // Apply calendar months and days separately in session time, then elapsed time.
    for (is_month, delta) in [(true, months), (false, days)] {
        if delta == 0 {
            continue;
        }
        let local = value
            .checked_add(i64::from(zone.offset(value)?.0) * 1_000_000)
            .ok_or_else(range)?;
        let days = local.div_euclid(DAY as i64);
        let shifted = if is_month {
            let (year, month, day) = julian_to_date(days + EPOCH);
            let n = year * 12 + month - 1 + i64::from(delta);
            let year = n.div_euclid(12);
            let month = n.rem_euclid(12) + 1;
            let first = date_to_julian(year, month, 1);
            let last = date_to_julian(year, month + 1, 1) - 1;
            i128::from((first + day - 1).min(last) - EPOCH)
        } else {
            i128::from(days) + i128::from(delta)
        };
        let micros = shifted * DAY + i128::from(local).rem_euclid(DAY);
        value = zone.local_to_utc(i64::try_from(micros).map_err(|_| range())?)?;
        if !(MIN_TIMESTAMP..END_TIMESTAMP).contains(&value) {
            return Err(range());
        }
    }
    value
        .checked_add(micros)
        .filter(|v| (MIN_TIMESTAMP..END_TIMESTAMP).contains(v))
        .ok_or_else(range)
}

pub(super) fn subtract(left: Value, right: Value, context: EvaluationContext) -> Result<Value> {
    let (a, b) = match (left, right) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (Value::Timestamp(a), Value::Timestamp(b))
        | (Value::Timestamptz(a), Value::Timestamptz(b)) => (a, b),
        (Value::Timestamp(a), Value::Timestamptz(b)) => {
            (super::timestamptz::from_timestamp(a, context.timezone)?, b)
        }
        (Value::Timestamptz(a), Value::Timestamp(b)) => {
            (a, super::timestamptz::from_timestamp(b, context.timezone)?)
        }
        _ => return Err(SqlError::new("XX000", "invalid timestamp operands")),
    };
    if let Some(result) = infinite_difference(a, b) {
        return result;
    }
    let delta = i128::from(
        a.checked_sub(b)
            .ok_or_else(|| SqlError::new("22008", "interval out of range"))?,
    );
    Ok(Value::Scalar(
        Kind::Interval,
        Interval {
            months: 0,
            days: delta / DAY,
            micros: delta % DAY,
        }
        .postgres(),
    ))
}

fn infinite_difference(a: i64, b: i64) -> Option<Result<Value>> {
    if !matches!(a, i64::MIN | i64::MAX) && !matches!(b, i64::MIN | i64::MAX) {
        return None;
    }
    if a == b {
        return Some(Err(SqlError::new("22008", "interval out of range")));
    }
    let text = if a < b { "-infinity" } else { "infinity" };
    Some(Ok(Value::Scalar(Kind::Interval, text.into())))
}

pub(super) fn age(left: Value, right: Value, zone: super::timezone::TimeZone) -> Result<Value> {
    use super::timestamp::{date_to_julian, julian_to_date};
    let (a, b, zoned) = match (left, right) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (Value::Timestamp(a), Value::Timestamp(b)) => (a, b, false),
        (Value::Timestamptz(a), Value::Timestamptz(b)) => (a, b, true),
        _ => return Err(SqlError::new("XX000", "invalid timestamp age operands")),
    };
    if let Some(result) = infinite_difference(a, b) {
        return result;
    }
    let (early, late, sign) = if a < b { (a, b, -1_i128) } else { (b, a, 1) };
    // Determine chronology before converting either instant across a DST fold.
    let local = |value: i64| -> Result<i64> {
        if !zoned {
            return Ok(value);
        }
        value
            .checked_add(i64::from(zone.offset(value)?.0) * 1_000_000)
            .ok_or_else(|| SqlError::new("22008", "timestamp out of range"))
    };
    let (early, late) = (local(early)?, local(late)?);
    let calendar = |value| {
        julian_to_date(i64::from(super::date::from_timestamp(value)) + date_to_julian(2000, 1, 1))
    };
    let (y1, m1, d1) = calendar(early);
    let (y2, m2, d2) = calendar(late);
    let time = i128::from(late).rem_euclid(DAY) - i128::from(early).rem_euclid(DAY);
    let mut days = d2 - d1 - i64::from(time < 0);
    let mut months = (y2 - y1) * 12 + m2 - m1;
    if days < 0 {
        // Borrow the length of the earlier month, even across leap years.
        let next = if m1 == 12 {
            date_to_julian(y1 + 1, 1, 1)
        } else {
            date_to_julian(y1, m1 + 1, 1)
        };
        days += next - date_to_julian(y1, m1, 1);
        months -= 1;
    }
    let age = Interval {
        months: sign * i128::from(months),
        days: sign * i128::from(days),
        micros: sign * time.rem_euclid(DAY),
    };
    Ok(Value::Scalar(Kind::Interval, age.postgres()))
}

pub(super) fn epoch(input: Value) -> Result<Value> {
    let text = match input {
        Value::Null => return Ok(Value::Null),
        Value::Scalar(Kind::Interval, text) => text,
        _ => return Err(SqlError::new("XX000", "invalid epoch input")),
    };
    interval_part("epoch", &text, false)
}

fn interval_part(field: &str, text: &str, float: bool) -> Result<Value> {
    let field = field.to_ascii_lowercase();
    let part = match field.as_str() {
        "quarter" | "qtr" => "quarter",
        "decade" | "decades" | "dec" | "decs" => "decade",
        "century" | "centuries" | "cent" | "c" => "century",
        "millennium" | "millenniums" | "millennia" | "mil" | "mils" => "millennium",
        "epoch" => "epoch",
        "isoyear" | "timezone" | "timezone_hour" | "timezone_minute" | "dow" | "doy" | "isodow"
        | "julian" | "ago" => {
            return Err(SqlError::new(
                "0A000",
                format!(r#"unit "{field}" not supported for type interval"#),
            ));
        }
        _ => unit(&field).ok_or_else(|| {
            SqlError::new(
                "22023",
                format!(r#"unit "{field}" not recognized for type interval"#),
            )
        })?,
    };
    if text.ends_with("infinity") {
        return match part {
            "hour" | "day" | "year" | "decade" | "century" | "millennium" | "epoch" => {
                if float {
                    let n = if text.starts_with('-') {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    };
                    Ok(Value::Float8(super::float8::Float8::new(n)))
                } else {
                    Ok(Value::Numeric(super::numeric::input(text)?))
                }
            }
            _ => Ok(Value::Null),
        };
    }
    let v = Interval::read(text)?;
    let (n, scale) = match part {
        "us" => (v.micros % MINUTE, 0),
        "ms" => (v.micros % MINUTE, 3),
        "sec" => (v.micros % MINUTE, 6),
        "min" => (v.micros / MINUTE % 60, 0),
        "hour" => (v.micros / HOUR, 0),
        "day" => (v.days, 0),
        "week" => (v.days / 7, 0),
        "mon" => (v.months % 12, 0),
        "quarter" => (v.months % 12 / 3 + if v.months < 0 { -1 } else { 1 }, 0),
        "year" => (v.months / 12, 0),
        "decade" => (v.months / 120, 0),
        "century" => (v.months / 1200, 0),
        "millennium" => (v.months / 12000, 0),
        "epoch" => {
            // PostgreSQL uses 365.25 days per whole year and 30 per remaining month.
            let years = (v.months / 12) * (365 * DAY + DAY / 4);
            let months = v.months % 12 * 30 * DAY;
            if float {
                // date_part adds seconds in field order, rounding at each step.
                let n = v.micros as f64 / SECOND as f64
                    + (years / SECOND) as f64
                    + (months / SECOND) as f64
                    + (v.days * DAY / SECOND) as f64;
                return Ok(Value::Float8(super::float8::Float8::new(n)));
            }
            (years + months + v.days * DAY + v.micros, 6)
        }
        _ => return Err(unsupported()),
    };
    scaled_part(n, scale, float, false)
}

pub(super) fn time_part(
    unit: Value,
    input: Value,
    float: bool,
    zone: super::timezone::TimeZone,
) -> Result<Value> {
    let (field, micros, offset) = match (unit, input) {
        (Value::Null, _) | (_, Value::Null) => return Ok(Value::Null),
        (Value::Text(field), Value::Timestamptz(v)) => {
            return super::timestamp_fields::part(&field, v, float, Some(zone));
        }
        (Value::Text(field), Value::Timestamp(v)) => {
            return super::timestamp_fields::part(&field, v, float, None);
        }
        (Value::Text(field), Value::Date(v)) => return super::date::part(&field, v, float),
        (Value::Text(field), Value::Scalar(Kind::Interval, text)) => {
            return interval_part(&field, &text, float);
        }
        (Value::Text(field), Value::Scalar(Kind::Time, text)) => {
            (field, clock(&text, false)?, None)
        }
        (Value::Text(field), Value::Timetz(v)) => {
            (field, i128::from(v.micros), Some(i128::from(v.east)))
        }
        _ => return Err(SqlError::new("XX000", "invalid time part operands")),
    };
    let ty = if offset.is_some() {
        "time with time zone"
    } else {
        "time without time zone"
    };
    let east = offset.unwrap_or_default();
    let sec = micros % MINUTE;
    let (n, scale) = match field.to_ascii_lowercase().as_str() {
        "microsecond" | "microseconds" | "us" | "usec" | "usecs" => (sec, 0),
        "millisecond" | "milliseconds" | "ms" | "msec" | "msecs" => (sec, 3),
        "second" | "seconds" | "s" | "sec" | "secs" => (sec, 6),
        "minute" | "minutes" | "m" | "min" | "mins" => (micros / MINUTE % 60, 0),
        "hour" | "hours" | "h" | "hr" | "hrs" => (micros / HOUR, 0),
        "epoch" => (micros - east * SECOND, 6),
        "timezone" if offset.is_some() => (east, 0),
        "timezone_hour" if offset.is_some() => (east / 3600, 0),
        "timezone_minute" if offset.is_some() => (east / 60 % 60, 0),
        "day" | "days" | "week" | "month" | "year" | "quarter" | "decade" | "century"
        | "millennium" | "isoyear" | "timezone" | "timezone_hour" | "timezone_minute" | "dow"
        | "doy" | "isodow" | "julian" => {
            return Err(SqlError::new(
                "0A000",
                format!("unit \"{field}\" not supported for type {ty}"),
            ));
        }
        _ => {
            return Err(SqlError::new(
                "22023",
                format!("unit \"{field}\" not recognized for type {ty}"),
            ));
        }
    };
    scaled_part(n, scale, float, field.eq_ignore_ascii_case("epoch"))
}

pub(super) fn scaled_part(n: i128, scale: u32, float: bool, epoch: bool) -> Result<Value> {
    let factor = 10_i128.pow(scale);
    if float {
        let value = if scale == 0 || epoch {
            n as f64 / factor as f64
        } else {
            (n / SECOND * (SECOND / factor)) as f64 + (n % SECOND) as f64 / factor as f64
        };
        return Ok(Value::Float8(super::float8::Float8::new(value)));
    }
    let number = if scale == 0 {
        n.to_string()
    } else {
        format!(
            "{}{}.{:0width$}",
            if n < 0 { "-" } else { "" },
            n.abs() / factor,
            n.abs() % factor,
            width = scale as usize
        )
    };
    Ok(Value::Numeric(super::numeric::input(&number)?))
}

pub(super) fn timestamp_zone_offset(text: &str) -> Result<i32> {
    let invalid =
        |reason: &str| SqlError::new("22023", format!("interval time zone \"{text}\" {reason}"));
    if text.ends_with("infinity") {
        return Err(invalid("must be finite"));
    }
    let v = Interval::read(text)?;
    if v.months != 0 || v.days != 0 {
        return Err(invalid("must not include months or days"));
    }
    i32::try_from(v.micros / SECOND)
        .map_err(|_| SqlError::new("0A000", "time zone displacement exceeds supported range"))
}

pub(super) fn zone_offset(text: &str) -> Result<i32> {
    let seconds = timestamp_zone_offset(text)?;
    if seconds.unsigned_abs() >= 16 * 3600 {
        return Err(SqlError::new(
            "0A000",
            "time zone displacement exceeds supported range",
        ));
    }
    Ok(seconds)
}

pub(super) fn verbose_zone_interval(text: &str) -> Result<String> {
    if text.ends_with("infinity") {
        return Ok(text.to_owned());
    }
    let value = Interval::read(text)?;
    // The first nonzero component determines the sign of the entire display.
    let ago = [value.months, value.days, value.micros]
        .into_iter()
        .find(|n| *n != 0)
        .is_some_and(|n| n < 0);
    let sign = if ago { -1 } else { 1 };
    let us = sign * value.micros;
    let mut fields = Vec::new();
    for (n, unit) in [
        (sign * value.months / 12, "year"),
        (sign * value.months % 12, "mon"),
        (sign * value.days, "day"),
        (us / HOUR, "hour"),
        (us / MINUTE % 60, "min"),
    ] {
        if n != 0 {
            fields.push(format!("{n} {unit}{}", if n == 1 { "" } else { "s" }));
        }
    }
    if us % MINUTE != 0 {
        fields.push(format!(
            "{}{}{} sec{}",
            if us < 0 { "-" } else { "" },
            us.abs() / SECOND % 60,
            fraction(us),
            if us.abs() % MINUTE == SECOND { "" } else { "s" }
        ));
    }
    if fields.is_empty() {
        fields.push("0".into());
    }
    if ago {
        fields.push("ago".into());
    }
    Ok(format!("@ {}", fields.join(" ")))
}
