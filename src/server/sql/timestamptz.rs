use super::{timestamp, timezone::TimeZone, types::*};

// A deliberately narrower finite domain than PostgreSQL's timestamp range.
// The upper bound includes every representable UUIDv7 timestamp and uses
// equivalent Gregorian cycles for future timezone offsets.
pub const MIN: i64 = timestamp::MIN_TIMESTAMP + 38 * 86_400_000_000; // 4713-01-01 BC UTC
pub const END: i64 = 290_292_422_400_000_000; // 11199-01-01 UTC, exclusive

pub fn valid(value: i64) -> bool {
    value == i64::MIN || value == i64::MAX || (MIN..END).contains(&value)
}

pub fn validate_input(value: i64) -> Result<()> {
    if !timestamp::valid_input(value) {
        return Err(SqlError::new("22008", "timestamp out of range"));
    }
    if !valid(value) {
        return Err(SqlError::new(
            "0A000",
            "finite timestamptz values currently support UTC years 4713 BC through 11198 AD",
        ));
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
    Ok(value + i64::from(zone.offset(value)?.0) * 1_000_000)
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

pub fn input(original: &str, session_zone: TimeZone) -> Result<i64> {
    let mut text = original.trim_matches(|c| matches!(c, ' ' | '\t'..='\r'));
    match text.to_ascii_lowercase().as_str() {
        "infinity" | "+infinity" => return Ok(i64::MAX),
        "-infinity" => return Ok(i64::MIN),
        "epoch" => return Ok(-946_684_800_000_000),
        _ => {}
    }
    if text.contains(',') {
        return long_date(text);
    }
    // ISO output places BC after the UTC offset. Keep the era with the
    // local calendar fields while parsing the zone independently.
    let era = text
        .rsplit_once(char::is_whitespace)
        .and_then(|(prefix, suffix)| {
            if suffix.eq_ignore_ascii_case("bc") || suffix.eq_ignore_ascii_case("ad") {
                text = prefix.trim_end();
                Some(suffix)
            } else {
                None
            }
        });
    let mut zone = session_zone;
    let mut offset = None;
    let mut explicit_zone = false;
    if text.ends_with(['Z', 'z']) {
        text = &text[..text.len() - 1];
        zone = TimeZone::Utc;
        explicit_zone = true;
    } else if let Some((prefix, suffix)) = text.rsplit_once(char::is_whitespace) {
        if let Some(named) = TimeZone::from_name(suffix) {
            zone = named;
            text = prefix.trim_end();
            explicit_zone = true;
        } else if suffix.bytes().any(|b| b.is_ascii_alphabetic())
            && !suffix.eq_ignore_ascii_case("bc")
            && !suffix.eq_ignore_ascii_case("ad")
        {
            return Err(unsupported());
        }
    }
    // Numeric offsets occur after the date, never at its separating hyphens.
    if let Some(start) = text.find(|c: char| c == 'T' || c == 't' || c.is_ascii_whitespace()) {
        if let Some(at) = text[start..].find(['+', '-']) {
            if explicit_zone {
                return Err(SqlError::new(
                    "22007",
                    "multiple time zones in timestamptz input",
                ));
            }
            let at = start + at;
            offset = Some(numeric_offset(&text[at..])?);
            text = text[..at].trim_end();
        }
    }
    let local = if let Some(era) = era {
        timestamp::input(&format!("{text} {era}"))?
    } else {
        timestamp::input(text)?
    };
    if let Some(offset) = offset {
        let value = local
            .checked_sub(offset)
            .ok_or_else(|| SqlError::new("22008", "timestamp out of range"))?;
        validate_input(value)?;
        Ok(value)
    } else {
        from_timestamp(local, zone)
    }
}

pub fn output(value: i64, zone: TimeZone, postgres_style: bool) -> String {
    assert!(valid(value), "invalid timestamptz reached output");
    if value == i64::MIN || value == i64::MAX {
        return timestamp::output(value, postgres_style);
    }
    let (offset, abbreviation) = zone.offset(value).expect("bounded stored timestamptz");
    let local = value + i64::from(offset) * 1_000_000;
    let mut result = timestamp::output(local, postgres_style);
    let bc = result.ends_with(" BC");
    if bc {
        result.truncate(result.len() - 3);
    }
    if postgres_style {
        result.push(' ');
        result.push_str(&abbreviation);
    } else {
        result.push(if offset < 0 { '-' } else { '+' });
        let offset = offset.unsigned_abs();
        result.push_str(&format!("{:02}", offset / 3600));
        if offset % 3600 != 0 {
            result.push_str(&format!(":{:02}", offset / 60 % 60));
            if offset % 60 != 0 {
                result.push_str(&format!(":{:02}", offset % 60));
            }
        }
    }
    if bc {
        result.push_str(" BC");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_bounds_are_calendar_bounds() {
        assert_eq!(timestamp::input("4713-01-01 BC").unwrap(), MIN);
        assert_eq!(timestamp::input("11199-01-01").unwrap(), END);
        for zone in [TimeZone::Utc, TimeZone::LosAngeles] {
            for value in [MIN, END - 1, i64::MIN, i64::MAX] {
                assert!(!output(value, zone, false).is_empty());
                assert!(!output(value, zone, true).is_empty());
            }
        }
        assert_eq!(validate_input(MIN - 1).unwrap_err().code, "0A000");
        assert_eq!(validate_input(END).unwrap_err().code, "0A000");
        assert_eq!(
            validate_input(timestamp::END_TIMESTAMP).unwrap_err().code,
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
            assert_eq!(output(value, TimeZone::LosAngeles, false), rendered);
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
