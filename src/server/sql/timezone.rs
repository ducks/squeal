pub(super) mod views;
use std::sync::OnceLock;

use jiff::{Timestamp, civil::DateTime};

use super::types::{Result, SqlError};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeZone {
    #[default]
    Utc,
    LosAngeles,
}

const UNIX_EPOCH_MICROS: i64 = 946_684_800_000_000;

pub(super) fn los_angeles() -> &'static jiff::tz::TimeZone {
    static ZONE: OnceLock<jiff::tz::TimeZone> = OnceLock::new();
    ZONE.get_or_init(|| {
        jiff::tz::TimeZone::tzif(
            "America/Los_Angeles",
            include_bytes!("../../../data/timezone/Los_Angeles"),
        )
        .expect("checked, pinned Los Angeles TZif data")
    })
}

pub(super) fn instant(value: i64) -> Result<Timestamp> {
    value
        .checked_add(UNIX_EPOCH_MICROS)
        .and_then(|value| Timestamp::from_microsecond(value).ok())
        .ok_or_else(|| {
            SqlError::new(
                "0A000",
                "timestamp exceeds supported timezone conversion range",
            )
        })
}

// The pinned Los Angeles TZif tail repeats Gregorian rules every 400
// years. Fold far-future dates into jiff's civil range for offset lookups.
fn cycle(value: i64) -> i64 {
    const STEP: i64 = 146_097 * 86_400_000_000;
    if value >= 252_424_080_000_000_000 {
        3 * STEP
    } else {
        0
    }
}

impl TimeZone {
    pub fn from_name(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("UTC") {
            Some(Self::Utc)
        } else if name.eq_ignore_ascii_case("America/Los_Angeles") {
            Some(Self::LosAngeles)
        } else {
            None
        }
    }

    pub fn local_to_utc(self, value: i64) -> Result<i64> {
        if self == Self::Utc {
            return Ok(value);
        }
        let delta = cycle(value);
        let local: DateTime = jiff::tz::TimeZone::UTC.to_datetime(instant(value - delta)?);
        // PostgreSQL chooses the pre-transition offset in a gap and the
        // post-transition offset in an overlap. Both yield the later instant.
        let utc = los_angeles()
            .to_ambiguous_timestamp(local)
            .later()
            .map_err(|_| {
                SqlError::new(
                    "0A000",
                    "timestamp exceeds supported timezone conversion range",
                )
            })?;
        Ok(utc.as_microsecond() - UNIX_EPOCH_MICROS + delta)
    }

    pub fn offset(self, value: i64) -> Result<(i32, String)> {
        if self == Self::Utc {
            return Ok((0, "UTC".into()));
        }
        let info = los_angeles().to_offset_info(instant(value - cycle(value))?);
        Ok((info.offset().seconds(), info.abbreviation().into()))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Abbreviations {
    #[default]
    Default,
    Australia,
    India,
}
impl Abbreviations {
    pub fn name(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Australia => "Australia",
            Self::India => "India",
        }
    }
    pub fn override_offset(self, name: &str) -> Option<i32> {
        if self == Self::Default {
            return None;
        }
        include_str!("../../../data/timezone/abbreviations.txt")
            .lines()
            .rev()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                if fields.next()? == self.name() && fields.next()?.eq_ignore_ascii_case(name) {
                    fields.next()?.parse().ok()
                } else {
                    None
                }
            })
    }
}
