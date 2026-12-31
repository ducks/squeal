use super::date::Style;
use super::{timestamp, timezone::TimeZone, types::*};

pub fn valid(value: i64) -> bool {
    timestamp::valid_input(value)
}

pub fn validate_input(value: i64) -> Result<()> {
    if !valid(value) {
        return Err(SqlError::new("22008", "timestamp out of range"));
    }
    Ok(())
}

pub fn round(value: i64, precision: Option<u8>) -> Result<i64> {
    validate_input(value)?;
    let value = timestamp::round(value, precision)?;
    validate_input(value)?;
    Ok(value)
}

pub fn from_timestamp(value: i64, zone: TimeZone) -> Result<i64> {
    if value == i64::MIN || value == i64::MAX {
        return Ok(value);
    }
    let value = zone.local_to_utc(value)?;
    validate_input(value)?;
    Ok(value)
}

pub fn to_timestamp(value: i64, zone: TimeZone) -> Result<i64> {
    validate_input(value)?;
    if value == i64::MIN || value == i64::MAX {
        return Ok(value);
    }
    value
        .checked_add(i64::from(zone.offset(value)?.0) * 1_000_000)
        .filter(|v| timestamp::valid_input(*v))
        .ok_or_else(|| SqlError::new("22008", "timestamp out of range"))
}

fn unsupported() -> SqlError {
    SqlError::new(
        "0A000",
        "timestamptz input supports numeric ISO dates/times, numeric offsets, UTC, America/Los_Angeles, epoch and infinity only",
    )
}

pub(super) fn numeric_offset(text: &str) -> Result<i64> {
    let syntax = || SqlError::new("22007", "invalid input syntax for numeric time zone");
    let sign = match text.as_bytes().first() {
        Some(b'+') => 1,
        Some(b'-') => -1,
        _ => return Err(syntax()),
    };
    let fields: Vec<&str> = text[1..].split(':').collect();
    if !text[1..].bytes().all(|b| b.is_ascii_digit() || b == b':') {
        return Err(syntax());
    }
    let number = |part: &str| -> Result<i64> {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(syntax());
        }
        part.parse().map_err(|_| syntax())
    };
    let (hour, minute, second) = match fields.as_slice() {
        [h] if h.len() <= 2 => (number(h)?, 0, 0),
        [hm] if hm.len() == 4 => (number(&hm[..2])?, number(&hm[2..])?, 0),
        [h, m] if h.len() <= 2 && m.len() == 2 => (number(h)?, number(m)?, 0),
        [h, m, s] if h.len() <= 2 && m.len() == 2 && s.len() == 2 => {
            (number(h)?, number(m)?, number(s)?)
        }
        _ => return Err(unsupported()),
    };
    if hour > 15 || minute > 59 || second > 59 {
        return Err(SqlError::new(
            "22009",
            "time zone displacement out of range",
        ));
    }
    Ok(sign * (hour * 3600 + minute * 60 + second) * 1_000_000)
}

fn long_date(text: &str) -> Result<i64> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let (weekday, rest) = text.split_once(',').ok_or_else(unsupported)?;
    if ![
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ]
    .iter()
    .any(|d| weekday.eq_ignore_ascii_case(d))
    {
        return Err(unsupported());
    }
    let mut fields = rest.split_ascii_whitespace();
    let mut field = || fields.next().ok_or_else(unsupported);
    let name = field()?;
    let month = MONTHS
        .iter()
        .position(|m| name.eq_ignore_ascii_case(m))
        .ok_or_else(unsupported)?
        + 1;
    let day = field()?.strip_suffix(',').ok_or_else(unsupported)?;
    let year = field()?;
    let (h, clock) = field()?.split_once(':').ok_or_else(unsupported)?;
    let hour = h
        .parse::<u8>()
        .ok()
        .filter(|v| (1..=12).contains(v))
        .ok_or_else(unsupported)?
        % 12;
    let hour = match field()?.to_ascii_lowercase().as_str() {
        "am" => hour,
        "pm" => hour + 12,
        _ => return Err(unsupported()),
    };
    let zone = field()?.to_ascii_uppercase();
    if fields.next().is_some() {
        return Err(unsupported());
    }
    // A GMT-prefixed offset has the opposite sign from an ISO offset.
    let offset = match zone.as_str() {
        "UTC" | "GMT" => 0,
        _ => numeric_offset(zone.strip_prefix("GMT").ok_or_else(unsupported)?)?,
    };
    let local = timestamp::input(&format!("{year}-{month:02}-{day} {hour:02}:{clock}"))?;
    let value = local
        .checked_add(offset)
        .ok_or_else(|| SqlError::new("22008", "timestamp out of range"))?;
    validate_input(value)?;
    Ok(value)
}

#[cfg(test)]
fn input(original: &str, timezone: TimeZone) -> Result<i64> {
    input_with_context(
        original,
        EvaluationContext {
            timezone,
            ..Default::default()
        },
    )
}

pub fn input_with_context(original: &str, context: EvaluationContext) -> Result<i64> {
    let text = original.trim_matches(|c| matches!(c, ' ' | '\t'..='\r'));
    match text.to_ascii_lowercase().as_str() {
        "infinity" | "+infinity" => Ok(i64::MAX),
        "-infinity" => Ok(i64::MIN),
        "epoch" => Ok(-946_684_800_000_000),
        _ if text.contains(',') => long_date(text),
        _ => timestamp::calendar_input::decode(original, context, true),
    }
}

pub(super) fn interpret(local: i64, name: &str, context: EvaluationContext) -> Result<i64> {
    if name.is_empty() {
        return from_timestamp(local, context.timezone);
    }
    if let Some(zone) = TimeZone::from_name(name) {
        return from_timestamp(local, zone);
    }
    if let Some(key) = super::timezone::views::session_abbrev(context.timezone, name)? {
        let candidate = context.timezone.local_to_utc(local)?;
        let east = super::timezone::views::offset_for(key, candidate, Some(name))?;
        return from_timestamp(local, TimeZone::Fixed(east));
    }
    if let Some(east) = context
        .abbreviation_set
        .override_offset(name)
        .or_else(|| super::timetz::fixed_offset(name))
    {
        return from_timestamp(local, TimeZone::Fixed(east));
    }
    if let Some(i) = name.find(['+', '-']).filter(|_| !name.contains('/')) {
        // A bare numeric displacement is east-positive. POSIX names prefix
        // a displacement west of UTC, independent of the abbreviation.
        let offset = numeric_offset(&name[i..])? / 1_000_000;
        let east = if i == 0 { offset } else { -offset };
        return from_timestamp(local, TimeZone::Fixed(east as i32));
    }
    let value = super::timezone::views::local_to_utc(name, local)?;
    validate_input(value)?;
    Ok(value)
}

pub fn output(value: i64, zone: TimeZone, style: Style) -> String {
    assert!(valid(value), "invalid timestamptz reached output");
    if value == i64::MIN || value == i64::MAX {
        return timestamp::output(value, style);
    }
    let (offset, abbreviation) = zone.offset(value).expect("bounded stored timestamptz");
    let local = value + i64::from(offset) * 1_000_000;
    let mut result = timestamp::output_local(local, style);
    let bc = result.ends_with(" BC");
    if bc {
        result.truncate(result.len() - 3);
    }
    if style != Style::Iso {
        result.push(' ');
        result.push_str(&abbreviation);
    } else {
        result.push_str(&super::timezone::displacement(offset));
    }
    if bc {
        result.push_str(" BC");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use timestamp::{END_TIMESTAMP as END, MIN_TIMESTAMP as MIN};

    #[test]
    fn relative_days_are_session_calendar_dates() {
        let relative = |now: &str, text: &str| {
            let context = EvaluationContext {
                timezone: TimeZone::LosAngeles,
                transaction_timestamp: Some(timestamp::input(now).unwrap()),
                ..Default::default()
            };
            input_with_context(text, context).unwrap()
        };
        // UTC March 9 is still March 8 locally. The next midnight uses
        // daylight time even though March 8 started on standard time.
        let now = "2026-03-09 01:00:00";
        assert_eq!(
            relative(now, "today"),
            timestamp::input("2026-03-08 08:00:00").unwrap()
        );
        assert_eq!(
            relative(now, "tomorrow"),
            timestamp::input("2026-03-09 07:00:00").unwrap()
        );
        assert_eq!(
            relative(now, "tomorrow EST"),
            timestamp::input("2026-03-09 05:00:00").unwrap()
        );
        assert_eq!(
            relative(now, "today 02:30"),
            timestamp::input("2026-03-08 10:30:00").unwrap()
        );
        // The first occurrence of 01:30 must not round-trip through a
        // local timestamp and become the second occurrence.
        let overlap = "2026-11-01 08:30:00";
        assert_eq!(relative(overlap, "now"), timestamp::input(overlap).unwrap());
        assert_eq!(
            relative(overlap, "tomorrow"),
            timestamp::input("2026-11-02 08:00:00").unwrap()
        );
    }

    #[test]
    fn supported_bounds_are_calendar_bounds() {
        assert_eq!(timestamp::input("4714-11-24 BC").unwrap(), MIN);
        assert_eq!(
            timestamp::input("294276-12-31 23:59:59.999999").unwrap(),
            END - 1
        );
        for zone in [TimeZone::Utc, TimeZone::LosAngeles] {
            for value in [MIN, END - 1, i64::MIN, i64::MAX] {
                assert!(!output(value, zone, Style::Iso).is_empty());
                assert!(
                    !output(value, zone, Style::Postgres(crate::sql::date::Order::Mdy)).is_empty()
                );
            }
        }
        assert_eq!(validate_input(MIN - 1).unwrap_err().code, "22008");
        assert_eq!(
            to_timestamp(END - 1, TimeZone::Fixed(3600))
                .unwrap_err()
                .code,
            "22008"
        );
        assert_eq!(
            to_timestamp(END - 1, TimeZone::Fixed(i32::MAX))
                .unwrap_err()
                .code,
            "22008"
        );
        assert_eq!(
            validate_input(timestamp::END_TIMESTAMP).unwrap_err().code,
            "22008"
        );
    }

    #[test]
    fn local_day_before_julian_zero_round_trips_as_an_instant() {
        for zone in [
            TimeZone::LosAngeles,
            TimeZone::Fixed(-57_599),
            TimeZone::Utc,
        ] {
            for value in [MIN, MIN + 1, MIN + 86_400_000_000 - 1] {
                let text = output(value, zone, Style::Iso);
                assert_eq!(input(&text, TimeZone::Utc).unwrap(), value, "{text}");
            }
        }
        assert_eq!(
            input("4714-11-23 16:00:00-08 BC", TimeZone::Utc).unwrap(),
            MIN
        );
        assert_eq!(
            input("4714-11-23 15:59:59.999999-08 BC", TimeZone::Utc)
                .unwrap_err()
                .code,
            "22008"
        );
        assert_eq!(
            to_timestamp(MIN, TimeZone::LosAngeles).unwrap_err().code,
            "22008"
        );
    }

    #[test]
    fn pinned_los_angeles_gap_and_overlap_choose_later_instant() {
        for (local, utc, rendered) in [
            (
                "2026-03-08 02:30:00",
                "2026-03-08 10:30:00",
                "2026-03-08 03:30:00-07",
            ),
            (
                "2026-11-01 01:30:00",
                "2026-11-01 09:30:00",
                "2026-11-01 01:30:00-08",
            ),
            (
                "1880-01-01 00:00:00",
                "1880-01-01 07:52:58",
                "1880-01-01 00:00:00-07:52:58",
            ),
        ] {
            let value = input(local, TimeZone::LosAngeles).unwrap();
            assert_eq!(value, timestamp::input(utc).unwrap());
            assert_eq!(output(value, TimeZone::LosAngeles, Style::Iso), rendered);
        }
    }

    #[test]
    fn numeric_offsets_and_precision_preserve_instants() {
        for text in [
            "2000-01-01 01:00:00+01",
            "1999-12-31 23:00:00-0100",
            "2000-01-01T00:00:00Z",
            "2000-01-01 00:00:01+00:00:01",
        ] {
            assert_eq!(input(text, TimeZone::LosAngeles).unwrap(), 0, "{text}");
        }
        assert_eq!(round(-500_000, Some(0)).unwrap(), -1_000_000);
        assert_eq!(
            input("2000-01-01 00:00:00+16", TimeZone::Utc)
                .unwrap_err()
                .code,
            "22009"
        );
        assert_eq!(input("now", TimeZone::Utc).unwrap_err().code, "0A000");
        for text in [
            "2000-01-01 00:00:00+01 UTC",
            "2000-01-01 00:00:00+01Z",
            "2000-01-01 00:00:00+éé",
        ] {
            assert_eq!(input(text, TimeZone::Utc).unwrap_err().code, "22007");
        }
    }
}
