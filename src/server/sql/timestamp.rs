use super::date::{Order, Style};
pub(super) mod calendar_input;
use super::types::*;

pub const MIN_TIMESTAMP: i64 = -211_813_488_000_000_000;
pub const END_TIMESTAMP: i64 = 9_223_371_331_200_000_000;
const DAY: i64 = 86_400_000_000;
const SECOND: i64 = 1_000_000;
const EPOCH_JULIAN: i64 = 2_451_545;

pub fn valid(value: i64) -> bool {
    // AdjustTimestampForTypmod can round the last finite input to END_TIMESTAMP.
    // PostgreSQL permits that computed value, but rejects it on text/binary input.
    value == END_TIMESTAMP || valid_input(value)
}

pub fn valid_input(value: i64) -> bool {
    value == i64::MIN || value == i64::MAX || (MIN_TIMESTAMP..END_TIMESTAMP).contains(&value)
}

fn whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r')
}

fn unsupported() -> SqlError {
    SqlError::new(
        "0A000",
        "timestamp input supports numeric ISO dates and times, BC/AD, epoch and infinity only",
    )
}

pub fn input_with_context(original: &str, context: EvaluationContext) -> Result<i64> {
    match original
        .trim_matches(whitespace)
        .to_ascii_lowercase()
        .as_str()
    {
        "infinity" | "+infinity" | "-infinity" | "epoch" => input(original),
        _ => calendar_input::decode(original, context, false),
    }
}

pub fn input(original: &str) -> Result<i64> {
    let mut text = original.trim_matches(whitespace);
    match text.to_ascii_lowercase().as_str() {
        "infinity" | "+infinity" => return Ok(i64::MAX),
        "-infinity" => return Ok(i64::MIN),
        "epoch" => return Ok(-946_684_800_000_000),
        "now" | "today" | "tomorrow" | "yesterday" | "allballs" => return Err(unsupported()),
        _ => {}
    }
    let syntax = || {
        SqlError::new(
            "22007",
            format!("invalid input syntax for type timestamp: \"{original}\""),
        )
    };
    let field = || {
        SqlError::new(
            "22008",
            format!("date/time field value out of range: \"{original}\""),
        )
    };
    let range = || SqlError::new("22008", format!("timestamp out of range: \"{original}\""));
    if text.contains('\0') || text.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(syntax());
    }
    let mut bc = false;
    if let Some((prefix, suffix)) = text.rsplit_once(whitespace) {
        if suffix.eq_ignore_ascii_case("bc") || suffix.eq_ignore_ascii_case("ad") {
            bc = suffix.eq_ignore_ascii_case("bc");
            text = prefix.trim_end_matches(whitespace);
        }
    }
    let (date, time) = match text.find(|c| whitespace(c) || c == 'T' || c == 't') {
        Some(at) => (&text[..at], Some(text[at + 1..].trim_matches(whitespace))),
        None => (text, None),
    };
    let pieces: Vec<_> = date.split('-').collect();
    if pieces.len() != 3 || pieces[0].len() < 4 {
        return Err(unsupported());
    }
    if pieces
        .iter()
        .any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(syntax());
    }
    let year: i64 = pieces[0].parse().map_err(|_| range())?;
    let month: i64 = pieces[1].parse().map_err(|_| field())?;
    let day: i64 = pieces[2].parse().map_err(|_| field())?;
    if year == 0 {
        return Err(field());
    }
    let year = if bc { 1 - year } else { year };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err(field().hint("Perhaps you need a different \"DateStyle\" setting."));
    }
    if !(-4713..=294276).contains(&year) {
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
    // A timestamp without time zone keeps the wall clock when a zone is supplied.
    let time = time.map(|clock| match clock.rsplit_once(whitespace) {
        Some((value, zone)) if zone.eq_ignore_ascii_case("UTC") => {
            value.trim_end_matches(whitespace)
        }
        _ => clock,
    });
    let time = if let Some((clock, at)) = time.and_then(|c| c.find(['+', '-']).map(|i| (c, i))) {
        super::timestamptz::numeric_offset(&clock[at..])?;
        Some(clock[..at].trim_end_matches(whitespace))
    } else {
        time
    };
    let micros = parse_time(time, syntax, field)?;
    let julian = date_to_julian(year, month, day);
    let value = (julian - EPOCH_JULIAN)
        .checked_mul(DAY)
        .and_then(|days| days.checked_add(micros))
        .ok_or_else(range)?;
    if !(MIN_TIMESTAMP..END_TIMESTAMP).contains(&value) {
        return Err(range());
    }
    Ok(value)
}

pub(super) fn parse_time(
    time: Option<&str>,
    syntax: impl Fn() -> SqlError,
    field: impl Fn() -> SqlError,
) -> Result<i64> {
    let mut micros = 0;
    if let Some(time) = time {
        if time.is_empty() {
            return Err(syntax());
        }
        if time
            .bytes()
            .any(|b| b.is_ascii_alphabetic() || b == b'+' || b == b'-' || b.is_ascii_whitespace())
        {
            return Err(unsupported());
        }
        let parts: Vec<_> = time.split(':').collect();
        if !(2..=3).contains(&parts.len()) {
            return Err(syntax());
        }
        let number = |part: &str| -> Result<i64> {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(syntax());
            }
            part.parse().map_err(|_| field())
        };
        let hour = number(parts[0])?;
        let minute = number(parts[1])?;
        let (second, fractional) = match parts.get(2) {
            Some(value) => match value.split_once('.') {
                Some((whole, fraction)) => {
                    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
                        return Err(syntax());
                    }
                    if fraction.len() > 6 {
                        return Err(SqlError::new(
                            "0A000",
                            "timestamp input with more than six fractional digits is not supported",
                        ));
                    }
                    let fraction = if fraction.is_empty() {
                        0
                    } else {
                        number(fraction)? * 10_i64.pow(6 - fraction.len() as u32)
                    };
                    (number(whole)?, fraction)
                }
                None => (number(value)?, 0),
            },
            None => (0, 0),
        };
        if hour > 24 || minute > 59 || second > 60 {
            return Err(field());
        }
        micros = ((hour * 60 + minute) * 60 + second) * SECOND + fractional;
        if micros > DAY {
            return Err(field());
        }
    }
    Ok(micros)
}

pub fn round(value: i64, precision: Option<u8>) -> Result<i64> {
    if !valid(value) {
        return Err(SqlError::new("22008", "timestamp out of range"));
    }
    if value == i64::MIN || value == i64::MAX {
        return Ok(value);
    }
    let Some(precision) = precision else {
        return Ok(value);
    };
    if precision > 6 {
        return Err(SqlError::new(
            "22023",
            format!("timestamp({precision}) precision must be between 0 and 6"),
        ));
    }
    let scale = 10_i128.pow(6 - precision as u32);
    let magnitude = i128::from(value).abs();
    let rounded = ((magnitude + scale / 2) / scale) * scale * i128::from(value.signum());
    let rounded =
        i64::try_from(rounded).map_err(|_| SqlError::new("22008", "timestamp out of range"))?;
    if !valid(rounded) {
        return Err(SqlError::new("22008", "timestamp out of range"));
    }
    Ok(rounded)
}

pub fn output(value: i64, style: Style) -> String {
    assert!(valid(value), "invalid timestamp reached output");
    if value == i64::MIN {
        return "-infinity".into();
    }
    if value == i64::MAX {
        return "infinity".into();
    }
    output_local(value, style)
}

// A displayed local date can cross the UTC input boundary by one day.
pub(super) fn output_local(value: i64, style: Style) -> String {
    let julian = value.div_euclid(DAY) + EPOCH_JULIAN;
    let time = value.rem_euclid(DAY);
    let (year, month, day) = julian_to_date(julian);
    let hour = time / (3600 * SECOND);
    let minute = time / (60 * SECOND) % 60;
    let second = time / SECOND % 60;
    let fractional = time % SECOND;
    let mut time = format!("{hour:02}:{minute:02}:{second:02}");
    if fractional != 0 {
        let fraction = format!("{fractional:06}");
        time.push('.');
        time.push_str(fraction.trim_end_matches('0'));
    }
    let display_year = if year <= 0 { 1 - year } else { year };
    let mut result = if let Style::Postgres(order) = style {
        let weekdays = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let months = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let weekday = weekdays[(julian + 1).rem_euclid(7) as usize];
        let month = months[(month - 1) as usize];
        if order == Order::Dmy {
            format!("{weekday} {day:02} {month} {time} {display_year:04}")
        } else {
            format!("{weekday} {month} {day:02} {time} {display_year:04}")
        }
    } else {
        format!("{} {time}", style.calendar(display_year, month, day))
    };
    if year <= 0 {
        result.push_str(" BC");
    }
    result
}

// date_to_julian and julian_to_date are translated from PostgreSQL 18.7
// src/backend/utils/adt/datetime.c date2j/j2date, using i64 intermediates.
//
// Portions Copyright (c) 1996-2026, PostgreSQL Global Development Group
// Portions Copyright (c) 1994, The Regents of the University of California
//
// Permission to use, copy, modify, and distribute this software and its
// documentation for any purpose, without fee, and without a written agreement
// is hereby granted, provided that the above copyright notice and this
// paragraph and the following two paragraphs appear in all copies.
//
// IN NO EVENT SHALL THE UNIVERSITY OF CALIFORNIA BE LIABLE TO ANY PARTY FOR
// DIRECT, INDIRECT, SPECIAL, INCIDENTAL, OR CONSEQUENTIAL DAMAGES, INCLUDING
// LOST PROFITS, ARISING OUT OF THE USE OF THIS SOFTWARE AND ITS
// DOCUMENTATION, EVEN IF THE UNIVERSITY OF CALIFORNIA HAS BEEN ADVISED OF THE
// POSSIBILITY OF SUCH DAMAGE.
//
// THE UNIVERSITY OF CALIFORNIA SPECIFICALLY DISCLAIMS ANY WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY
// AND FITNESS FOR A PARTICULAR PURPOSE. THE SOFTWARE PROVIDED HEREUNDER IS
// ON AN "AS IS" BASIS, AND THE UNIVERSITY OF CALIFORNIA HAS NO OBLIGATIONS TO
// PROVIDE MAINTENANCE, SUPPORT, UPDATES, ENHANCEMENTS, OR MODIFICATIONS.
pub(super) fn date_to_julian(mut year: i64, mut month: i64, day: i64) -> i64 {
    if month > 2 {
        month += 1;
        year += 4800;
    } else {
        month += 13;
        year += 4799;
    }
    let century = year / 100;
    year * 365 - 32167 + year / 4 - century + century / 4 + 7834 * month / 256 + day
}

pub(super) fn julian_to_date(mut julian: i64) -> (i64, i64, i64) {
    julian += 32044;
    let mut quad = julian / 146097;
    let extra = (julian - quad * 146097) * 4 + 3;
    julian += 60 + quad * 3 + extra / 146097;
    quad = julian / 1461;
    julian -= quad * 1461;
    let mut year = julian * 4 / 1461;
    julian = if year != 0 {
        (julian + 305) % 365
    } else {
        (julian + 306) % 366
    } + 123;
    year += quad * 4;
    quad = julian * 2141 / 65536;
    (
        year - 4800,
        (quad + 10) % 12 + 1,
        julian - 7834 * quad / 256,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_calendar_boundaries_and_iso_round_trip() {
        for (text, expected) in [
            ("2000-01-01 00:00:00", 0),
            ("1999-12-31 23:59:59.999999", -1),
            ("2000-01-01 00:00:00.000001", 1),
            ("1970-01-01 00:00:00", -946_684_800_000_000),
            ("4714-11-24 00:00:00 BC", MIN_TIMESTAMP),
            ("294276-12-31 23:59:59.999999", END_TIMESTAMP - 1),
        ] {
            assert_eq!(input(text).unwrap(), expected, "{text}");
            assert_eq!(output(expected, Style::Iso), text);
        }
        for text in [
            "0001-01-01 00:00:00 BC",
            "0001-01-01 00:00:00",
            "2000-02-29 12:34:56.1234",
            "2400-02-29 00:00:00",
        ] {
            assert_eq!(output(input(text).unwrap(), Style::Iso), text);
        }
        assert_eq!(
            input("2000-02-28 24:00").unwrap(),
            input("2000-02-29").unwrap()
        );
        assert_eq!(
            input("2000-01-01T23:59:60").unwrap(),
            input("2000-01-02").unwrap()
        );
    }

    #[test]
    fn rejects_invalid_fields_and_unsupported_forms() {
        for text in [
            "0000-01-01",
            "1900-02-29",
            "2000-02-30",
            "2000-13-01",
            "2000-01-32",
            "2000-01-01 24:00:00.000001",
            "2000-01-01 00:60:00",
            "294277-01-01",
            "4714-11-23 BC",
        ] {
            assert_eq!(input(text).unwrap_err().code, "22008", "{text}");
        }
        for offset in ["+02", "-03:30", "+00"] {
            assert_eq!(input(&format!("2000-01-01 00:00:00{offset}")).unwrap(), 0);
        }
        assert!(input("2000-01-01 00:00:00+99").is_err());
        for text in [
            "now",
            "today",
            "12/02/2026",
            "2000-01-01 00:00:00Z",
            "2000-01-01 00:00:00.0000001",
        ] {
            assert_eq!(input(text).unwrap_err().code, "0A000", "{text}");
        }
        for text in ["", "bad", "  Unknown  ", "notadate"] {
            assert_eq!(input(text).unwrap_err().code, "22007");
        }
        for text in ["2000-01-01T", "2000-01-01 00:", "2000-01-01 00:00:x"] {
            assert!(input(text).is_err(), "{text}");
        }
    }

    #[test]
    fn precision_rounds_relative_to_epoch_and_preserves_infinities() {
        for (value, precision, expected) in [
            (499_999, 0, 0),
            (500_000, 0, 1_000_000),
            (-500_000, 0, -1_000_000),
            (123_450, 4, 123_500),
            (-123_450, 4, -123_500),
            (1, 6, 1),
        ] {
            assert_eq!(round(value, Some(precision)).unwrap(), expected);
        }
        for value in [i64::MIN, i64::MAX] {
            assert_eq!(input(&output(value, Style::Iso)).unwrap(), value);
            assert_eq!(round(value, Some(0)).unwrap(), value);
            assert!(valid(value));
        }
        assert!(!valid(MIN_TIMESTAMP - 1));
        assert!(valid(END_TIMESTAMP));
        assert!(!valid_input(END_TIMESTAMP));
        assert!(!valid(END_TIMESTAMP + 1));
        assert_eq!(round(END_TIMESTAMP - 1, Some(0)).unwrap(), END_TIMESTAMP);
        assert_eq!(round(END_TIMESTAMP, Some(0)).unwrap(), END_TIMESTAMP);
        assert_eq!(output(END_TIMESTAMP, Style::Iso), "294277-01-01 00:00:00");
        assert_eq!(round(0, Some(7)).unwrap_err().code, "22023");
    }

    #[test]
    fn postgres_style_includes_weekday_and_preserves_fraction() {
        assert_eq!(
            output(0, Style::Postgres(Order::Mdy)),
            "Sat Jan 01 00:00:00 2000"
        );
        assert_eq!(
            output(-1, Style::Postgres(Order::Mdy)),
            "Fri Dec 31 23:59:59.999999 1999"
        );
    }
}
