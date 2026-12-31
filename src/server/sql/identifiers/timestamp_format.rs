//! Date/time pictures use longest matching tokens, with a modifier applying
//! only to the next field. All calendar calculations use astronomical years.
use super::{MAX_BYTES, limit};
use crate::sql::{
    number_format::ordinal,
    timestamp::{date_to_julian, julian_to_date},
    types::*,
};

pub(super) mod input;

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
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
const ROMAN: [&str; 12] = [
    "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII",
];

// Tokens are case sensitive. Only names have an additional title-case form.
const KEYS: &[&str] = &[
    "A.D.", "A.M.", "AD", "AM", "B.C.", "BC", "CC", "DAY", "DDD", "DD", "DY", "D", "FF1", "FF2",
    "FF3", "FF4", "FF5", "FF6", "FX", "HH24", "HH12", "HH", "IDDD", "ID", "IW", "IYYY", "IYY",
    "IY", "I", "J", "MI", "MM", "MONTH", "MON", "MS", "OF", "P.M.", "PM", "Q", "RM", "SSSSS",
    "SSSS", "SS", "TZH", "TZM", "TZ", "US", "WW", "W", "Y,YYY", "YYYY", "YYY", "YY", "Y",
];

fn keyword(s: &str) -> Option<&'static str> {
    let first = *s.as_bytes().first()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    KEYS.iter().copied().find(|key| {
        if key.as_bytes()[0] != first.to_ascii_uppercase() {
            return false;
        }
        let Some(raw) = s.get(..key.len()) else {
            return false;
        };
        raw == *key
            || (raw.eq_ignore_ascii_case(key)
                && (raw.bytes().all(|c| !c.is_ascii_uppercase())
                    || matches!(raw, "Day" | "Dy" | "Month" | "Mon")))
    })
}

struct Field<'a> {
    key: &'static str,
    raw: &'a str,
    fill: bool,
    translate: bool,
    ordinal: Option<bool>,
}

impl Field<'_> {
    fn name(&self, name: &str, width: usize) -> String {
        let value = if self.raw == self.key {
            name.to_ascii_uppercase()
        } else if self.raw.as_bytes()[0].is_ascii_lowercase() {
            name.to_ascii_lowercase()
        } else {
            name.to_owned()
        };
        if self.fill || (self.translate && self.key != "RM") {
            value
        } else {
            format!("{value:width$}")
        }
    }

    fn suffix(&self, mut s: String, n: i64) -> String {
        if let Some(upper) = self.ordinal {
            s.push_str(&ordinal(n.unsigned_abs(), upper));
        }
        s
    }
}

fn render(mut mask: &str, field: impl Fn(Field<'_>) -> Result<String>) -> Result<Value> {
    if mask.is_empty() {
        return Ok(Value::Null);
    }
    if mask.len() > MAX_BYTES {
        return Err(limit());
    }
    let mut out = String::new();
    let mut quoted = false;
    while !mask.is_empty() {
        if !quoted {
            let fill = mask.starts_with("FM") || mask.starts_with("fm");
            let translate = mask.starts_with("TM") || mask.starts_with("tm");
            if fill || translate {
                mask = &mask[2..];
            }
            if let Some(key) = keyword(mask) {
                let raw = &mask[..key.len()];
                mask = &mask[key.len()..];
                let ordinal = if mask.starts_with("TH") {
                    Some(true)
                } else if mask.starts_with("th") {
                    Some(false)
                } else {
                    None
                };
                if ordinal.is_some() || mask.starts_with("SP") {
                    mask = &mask[2..];
                }
                out.push_str(&field(Field {
                    key,
                    raw,
                    fill,
                    translate,
                    ordinal,
                })?);
                if out.len() > MAX_BYTES {
                    return Err(limit());
                }
                continue;
            }
        }
        if let Some(rest) = mask.strip_prefix('"') {
            quoted = !quoted;
            mask = rest;
            continue;
        }
        if quoted && mask.starts_with('\\') || mask.starts_with("\\\"") {
            mask = &mask[1..];
        }
        let Some(c) = mask.chars().next() else { break };
        mask = &mask[c.len_utf8()..];
        out.push(c);
        if out.len() > MAX_BYTES {
            return Err(limit());
        }
    }
    Ok(Value::Text(out))
}

fn historical(year: i64) -> i64 {
    if year <= 0 { 1 - year } else { year }
}

pub(super) fn timestamp(
    value: i64,
    mask: &str,
    zone: Option<crate::sql::timezone::TimeZone>,
) -> Result<Value> {
    if matches!(value, i64::MIN | i64::MAX) {
        return Ok(Value::Null);
    }
    let (east, abbreviation) = match zone {
        Some(zone) => zone.offset(value)?,
        None => (0, String::new()),
    };
    let value = value
        .checked_add(i64::from(east) * 1_000_000)
        .ok_or_else(|| SqlError::new("22008", "timestamp out of range"))?;
    let sign = if east < 0 { '-' } else { '+' };
    let hours = east.unsigned_abs() / 3600;
    let minutes = east.unsigned_abs() / 60 % 60;
    let julian = value.div_euclid(86_400_000_000) + 2_451_545;
    let (year, month, day) = julian_to_date(julian);
    let doy = julian - date_to_julian(year, 1, 1) + 1;
    // The Thursday determines the ISO week year. Its first Monday
    // is the Monday of the week containing January 4.
    let dow = julian.rem_euclid(7);
    let iso_year = julian_to_date(julian + 3 - dow).0;
    let jan4 = date_to_julian(iso_year, 1, 4);
    let iso_day = julian - (jan4 - jan4.rem_euclid(7)) + 1;
    let seconds = value.div_euclid(1_000_000).rem_euclid(86400);
    let hour = seconds / 3600;
    let month_index = month as usize - 1;
    render(mask, |f| {
        let (number, width) = match f.key {
            "DAY" => return Ok(f.name(DAYS[dow as usize], 9)),
            "DY" => return Ok(f.name(&DAYS[dow as usize][..3], 0)),
            "MONTH" => return Ok(f.name(MONTHS[month_index], 9)),
            "MON" => return Ok(f.name(&MONTHS[month_index][..3], 0)),
            "RM" => return Ok(f.name(ROMAN[month_index], 4)),
            "AD" | "BC" => return Ok(f.name(if year > 0 { "AD" } else { "BC" }, 0)),
            "A.D." | "B.C." => return Ok(f.name(if year > 0 { "A.D." } else { "B.C." }, 0)),
            "AM" | "PM" => return Ok(f.name(if hour < 12 { "AM" } else { "PM" }, 0)),
            "A.M." | "P.M." => return Ok(f.name(if hour < 12 { "A.M." } else { "P.M." }, 0)),
            "Y,YYY" => {
                let n = historical(year);
                return Ok(f.suffix(format!("{},{:03}", n / 1000, n % 1000), n));
            }
            "YYYY" | "YYY" | "YY" | "Y" | "IYYY" | "IYY" | "IY" | "I" => {
                let n = historical(if f.key.starts_with('I') {
                    iso_year
                } else {
                    year
                });
                let width = f.key.len();
                (
                    if width == 4 {
                        n
                    } else {
                        n % 10_i64.pow(width as u32)
                    },
                    width,
                )
            }
            "CC" => {
                if year > 0 {
                    ((year - 1) / 100 + 1, 2)
                } else {
                    (year / 100 - 1, 3)
                }
            }
            "Q" => ((month - 1) / 3 + 1, 1),
            "MM" => (month, 2),
            "WW" => ((doy - 1) / 7 + 1, 2),
            "W" => ((day - 1) / 7 + 1, 1),
            "DDD" => (doy, 3),
            "DD" => (day, 2),
            "D" => ((dow + 1) % 7 + 1, 1),
            "J" => (julian, 1),
            "IDDD" => (iso_day, 3),
            "IW" => ((iso_day - 1) / 7 + 1, 2),
            "ID" => (dow + 1, 1),
            "HH" | "HH12" => ((hour + 11) % 12 + 1, 2),
            "HH24" => (hour, 2),
            "MI" => (seconds / 60 % 60, 2),
            "SS" => (seconds % 60, 2),
            "SSSS" | "SSSSS" => (seconds, 1),
            "MS" | "US" | "FF1" | "FF2" | "FF3" | "FF4" | "FF5" | "FF6" => {
                let width = match f.key {
                    "MS" => 3,
                    "US" => 6,
                    _ => usize::from(f.key.as_bytes()[2] - b'0'),
                };
                let n = value.rem_euclid(1_000_000) / 10_i64.pow(6 - width as u32);
                return Ok(f.suffix(format!("{n:0width$}"), n));
            }
            "FX" => return Ok(String::new()),
            "TZ" => return Ok(f.name(&abbreviation, 0)),
            "TZH" => return Ok(format!("{sign}{hours:02}")),
            "TZM" => return Ok(format!("{minutes:02}")),
            "OF" => {
                let width = if f.fill { 0 } else { 2 };
                let mut offset = format!("{sign}{hours:0width$}");
                if east % 3600 != 0 {
                    offset.push_str(&format!(":{minutes:02}"));
                }
                return Ok(offset);
            }
            _ => unreachable!("unknown timestamp format token"),
        };
        let width = if f.fill { 0 } else { width };
        Ok(f.suffix(format!("{number:0width$}"), number))
    })
}

pub(super) fn interval(text: &str, mask: &str) -> Result<Value> {
    if text.ends_with("infinity") {
        return Ok(Value::Null);
    }
    let (months, _, _) = crate::sql::clock_types::interval_parts(text)?;
    render(mask, |f| {
        if f.key != "RM" {
            return Err(SqlError::new("0A000", "unsupported interval format field"));
        }
        if months == 0 {
            return Ok(String::new());
        }
        let index = if months < 0 {
            months.rem_euclid(12)
        } else {
            (months - 1) % 12
        };
        Ok(f.name(ROMAN[index as usize], 4))
    })
}
