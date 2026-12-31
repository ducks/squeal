pub(super) mod views;
use std::sync::OnceLock;

use jiff::{Timestamp, civil::DateTime};

use super::types::{Result, SqlError};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeZone {
    #[default]
    Utc,
    LosAngeles,
    Named(&'static str),
    Rules([u8; 31]),
    Fixed(i32), // seconds east of UTC
    Posix {
        east: i32,
        sign: Option<char>,
    },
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

// POSIX transition rules in a TZif footer repeat every 400 Gregorian
// years. For far-future dates use a complete cycle starting in 2400,
// beyond the explicit transitions, only while looking up offsets.
fn cycle(value: i64) -> i64 {
    const STEP: i64 = 146_097 * 86_400_000_000;
    if value >= 2 * STEP {
        (value / STEP - 1) * STEP
    } else {
        0
    }
}

pub(super) fn displacement(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let seconds = seconds.unsigned_abs();
    let mut text = format!("{sign}{:02}", seconds / 3600);
    if seconds % 3600 != 0 {
        text.push_str(&format!(":{:02}", seconds / 60 % 60));
        if seconds % 60 != 0 {
            text.push_str(&format!(":{:02}", seconds % 60));
        }
    }
    text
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

    pub fn from_setting(name: &str) -> Option<Self> {
        if let Some(zone) = Self::from_name(name) {
            return Some(zone);
        }
        if let Some((label, _)) = name.strip_prefix('<').and_then(|s| s.split_once('>')) {
            let micros = super::timestamptz::numeric_offset(label).ok()?;
            let zone = Self::Fixed((micros / 1_000_000) as i32);
            return (zone.setting() == name).then_some(zone);
        }
        // POSIX names count offsets west of UTC and may include DST rules.
        // Keep the session setting bounded, without interning client strings.
        if name.len() <= 31
            && name.is_ascii()
            && name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && name.bytes().any(|b| b.is_ascii_digit())
            && !name.contains('\0')
            && jiff::tz::TimeZone::posix(name).is_ok()
        {
            let mut spec = [0; 31];
            spec[..name.len()].copy_from_slice(name.as_bytes());
            return Some(Self::Rules(spec));
        }
        if name.contains('/') {
            return views::canonical(name).ok()?.map(Self::Named);
        }
        if name.contains(':') {
            // POSIX displacements count west. Retain the original sign
            // (including signed zero) for SHOW and current_setting.
            let sign = name.chars().next().filter(|c| matches!(c, '+' | '-'));
            let digits = &name[usize::from(sign.is_some())..];
            if digits.len() != 5 || digits.as_bytes()[2] != b':' {
                return None;
            }
            let signed = format!("{}{digits}", sign.unwrap_or('+'));
            let micros = super::timestamptz::numeric_offset(&signed).ok()?;
            return Some(Self::Posix {
                east: -(micros / 1_000_000) as i32,
                sign,
            });
        }
        // Numeric GUC values count hours east, unlike POSIX zone strings.
        let seconds = (name.parse::<f64>().ok()? * 3600.0).trunc();
        (seconds.abs() < 16.0 * 3600.0).then_some(Self::Fixed(seconds as i32))
    }

    pub fn setting(self) -> String {
        match self {
            Self::Rules(spec) => String::from_utf8_lossy(&spec).trim_end_matches('\0').into(),
            Self::Utc => "UTC".into(),
            Self::LosAngeles => "America/Los_Angeles".into(),
            Self::Named(name) => name.into(),
            Self::Posix { east, sign } => {
                let seconds = east.unsigned_abs();
                let mut name = format!("{:02}:{:02}", seconds / 3600, seconds / 60 % 60);
                if let Some(sign) = sign {
                    name.insert(0, sign);
                }
                name
            }
            Self::Fixed(east) => {
                let label = displacement(east);
                let sign = if east < 0 { '+' } else { '-' };
                format!("<{label}>{sign}{}", &label[1..])
            }
        }
    }

    pub(super) fn fixed_offset(self) -> Option<i32> {
        match self {
            Self::Fixed(east) | Self::Posix { east, .. } => Some(east),
            _ => None,
        }
    }

    fn rules(self) -> Result<jiff::tz::TimeZone> {
        jiff::tz::TimeZone::posix(&self.setting())
            .map_err(|_| SqlError::new("22023", "invalid POSIX time zone"))
    }
    pub fn local_to_utc(self, value: i64) -> Result<i64> {
        if self == Self::Utc {
            return Ok(value);
        }
        if let Some(east) = self.fixed_offset() {
            return value
                .checked_sub(i64::from(east) * 1_000_000)
                .ok_or_else(|| SqlError::new("22008", "timestamp out of range"));
        }
        if let Self::Named(name) = self {
            return views::local_to_utc(name, value);
        }
        let delta = cycle(value);
        let local: DateTime = jiff::tz::TimeZone::UTC.to_datetime(instant(value - delta)?);
        // PostgreSQL chooses the pre-transition offset in a gap and the
        // post-transition offset in an overlap. Both yield the later instant.
        let rules;
        let zone = if matches!(self, Self::Rules(_)) {
            rules = self.rules()?;
            &rules
        } else {
            los_angeles()
        };
        let utc = zone.to_ambiguous_timestamp(local).later().map_err(|_| {
            SqlError::new(
                "0A000",
                "timestamp exceeds supported timezone conversion range",
            )
        })?;
        (utc.as_microsecond() - UNIX_EPOCH_MICROS)
            .checked_add(delta)
            .ok_or_else(|| SqlError::new("22008", "timestamp out of range"))
    }

    pub fn offset(self, value: i64) -> Result<(i32, String)> {
        if self == Self::Utc {
            return Ok((0, "UTC".into()));
        }
        if let Self::Fixed(east) = self {
            return Ok((east, displacement(east)));
        }
        if let Self::Posix { east, .. } = self {
            return Ok((east, String::new()));
        }
        let now = instant(value - cycle(value))?;
        let rules;
        let zone = if matches!(self, Self::Rules(_)) {
            rules = self.rules()?;
            &rules
        } else if let Self::Named(name) = self {
            views::at(name, now)?
        } else {
            los_angeles()
        };
        let info = zone.to_offset_info(now);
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
