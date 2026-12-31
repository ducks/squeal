//! Inverse date and time pictures. A field followed by another numeric
//! field must leave enough digits for the next one. A separator or FM
//! permits variable width, including years longer than four digits.
use super::{DAYS, MAX_BYTES, MONTHS, ROMAN, keyword, limit};
use crate::sql::{
    date,
    timestamp::{date_to_julian, julian_to_date},
    timestamptz, timetz,
    timezone::{TimeZone, views},
    types::*,
};

const WIDTH_HINT: &str = "If your source string is not fixed-width, try using the \"FM\" modifier.";
const EPOCH: i64 = 2_451_545;

#[derive(Default)]
struct Fields {
    iso: Option<bool>,
    year: Option<i64>,
    year_width: usize,
    century: Option<i64>,
    bc: bool,
    month: Option<i64>,
    day: Option<i64>,
    weekday: Option<i64>,
    ordinal: Option<i64>,
    week: Option<i64>,
    month_week: Option<i64>,
    julian: Option<i64>,
    hour: Option<i64>,
    minute: Option<i64>,
    second: Option<i64>,
    clock12: bool,
    pm: bool,
    seconds: Option<i64>,
    ms: Option<i64>,
    us: Option<i64>,
    precision: Option<u8>,
    zone: Option<String>,
    negative: bool,
    east_hours: Option<i64>,
    east_minutes: Option<i64>,
}
fn set(slot: &mut Option<i64>, value: i64, key: &str) -> Result<()> {
    if slot.is_some_and(|old| old != value) {
        return Err(SqlError::new(
            "22007",
            format!("conflicting values for \"{key}\" field in formatting string"),
        )
        .detail("This value contradicts a previous setting for the same field type."));
    }
    *slot = Some(value);
    Ok(())
}
fn range(input: &str) -> SqlError {
    SqlError::new(
        "22008",
        format!("date/time field value out of range: \"{input}\""),
    )
}
fn invalid(key: &str, value: &str) -> SqlError {
    SqlError::new("22007", format!("invalid value \"{value}\" for \"{key}\""))
}
fn overflow(key: &str) -> SqlError {
    SqlError::new(
        "22008",
        format!("value for \"{key}\" in source string is out of range"),
    )
}
fn skip(s: &mut &str) {
    if let Some(c) = s.chars().next() {
        *s = &s[c.len_utf8()..];
    }
}
fn number(s: &mut &str, key: &str, width: usize, fixed: bool) -> Result<(i64, usize)> {
    let sign = usize::from(s.starts_with(['+', '-']));
    let len = s[sign..]
        .bytes()
        .take(if fixed { width } else { s.len() })
        .take_while(u8::is_ascii_digit)
        .count();
    let take = if fixed {
        width.min(sign + len)
    } else {
        sign + len
    };
    if fixed && s.len() < width {
        return Err(SqlError::new(
            "22007",
            format!("source string too short for \"{key}\" formatting field"),
        )
        .detail(format!(
            "Field requires {width} characters, but only {} remain.",
            s.len()
        ))
        .hint(WIDTH_HINT));
    }
    if len == 0 || take <= sign {
        return Err(invalid(key, &s.chars().take(width).collect::<String>())
            .detail("Value must be an integer."));
    }
    if fixed && take < width {
        return Err(invalid(key, &s.chars().take(width).collect::<String>())
            .detail(format!(
                "Field requires {width} characters, but only {take} could be parsed."
            ))
            .hint(WIDTH_HINT));
    }
    let n = s[..take].parse::<i32>().map_err(|_| {
        overflow(key).detail("Value must be in the range -2147483648 to 2147483647.")
    })?;
    *s = &s[take..];
    Ok((n.into(), take))
}
fn named(s: &mut &str, key: &str, choices: &[&str], short: bool) -> Result<i64> {
    for (i, word) in choices.iter().enumerate().rev() {
        let text = if short { &word[..3] } else { word };
        if s.get(..text.len())
            .is_some_and(|part| part.eq_ignore_ascii_case(text))
        {
            *s = &s[text.len()..];
            return Ok(i as i64 + 1);
        }
    }
    Err(invalid(key, s.split_whitespace().next().unwrap_or(""))
        .detail("The given value did not match any of the allowed values for this field."))
}
fn numeric(key: &str) -> bool {
    !matches!(
        key,
        "DAY"
            | "DY"
            | "MONTH"
            | "MON"
            | "RM"
            | "A.D."
            | "B.C."
            | "BC"
            | "AD"
            | "AM"
            | "PM"
            | "A.M."
            | "P.M."
            | "TZ"
            | "OF"
            | "FX"
    )
}
fn partial_year(n: i64) -> i64 {
    match n {
        0..=69 | 100..=519 => 2000 + n,
        70..=99 => 1900 + n,
        520..=999 => 1000 + n,
        _ => n,
    }
}
impl Fields {
    fn convention(&mut self, key: &str) -> Result<()> {
        let iso = match key {
            "I" | "IY" | "IYY" | "IYYY" | "IW" | "IDDD" | "ID" => true,
            "Y" | "YY" | "YYY" | "YYYY" | "Y,YYY" | "MM" | "MON" | "MONTH" | "RM" | "DD"
            | "DDD" | "D" | "WW" | "W" => false,
            _ => return Ok(()),
        };
        if self.iso.replace(iso).is_some_and(|prior| prior != iso) {
            return Err(
                SqlError::new("22007", "invalid combination of date conventions").hint(
                    "Do not mix Gregorian and ISO week date conventions in a formatting template.",
                ),
            );
        }
        Ok(())
    }
    fn zone(
        &mut self,
        s: &mut &str,
        key: &str,
        minus: bool,
        context: EvaluationContext,
    ) -> Result<()> {
        if key.eq_ignore_ascii_case("TZ") && s.starts_with(|c: char| c.is_ascii_alphabetic()) {
            let n = s.bytes().take_while(u8::is_ascii_alphabetic).count();
            for end in (1..=n.min(10)).rev() {
                let part = &s[..end];
                if views::session_abbrev(context.timezone, part)?.is_some()
                    || timetz::fixed_offset(part).is_some()
                    || views::dynamic_zone(part).is_some()
                    || context.abbreviation_set.override_offset(part).is_some()
                {
                    self.zone = Some(part.to_owned());
                    *s = &s[end..];
                    return Ok(());
                }
            }
            return Err(invalid(key, &s[..n]).detail("Time zone abbreviation is not recognized."));
        }
        self.negative = if s.starts_with(['+', '-', ' ']) {
            let neg = s.starts_with('-');
            skip(s);
            neg
        } else {
            minus
        };
        let (hours, _) = number(s, key, 2, false)?;
        set(&mut self.east_hours, hours, key)?;
        if !key.eq_ignore_ascii_case("TZH") && s.starts_with(':') {
            skip(s);
            set(&mut self.east_minutes, number(s, key, 2, false)?.0, key)?;
        }
        Ok(())
    }
    fn field(
        &mut self,
        s: &mut &str,
        key: &str,
        raw: &str,
        fixed: bool,
        minus: bool,
        context: EvaluationContext,
    ) -> Result<()> {
        self.convention(key)?;
        match key {
            "MON" | "MONTH" => set(&mut self.month, named(s, raw, &MONTHS, key == "MON")?, raw)?,
            "RM" => set(&mut self.month, named(s, raw, &ROMAN, false)?, raw)?,
            "DAY" | "DY" => {
                self.weekday = Some(named(s, raw, &DAYS, key == "DY")?);
            }
            "AD" | "BC" => self.bc = named(s, raw, &["AD", "BC"], false)? == 2,
            "A.D." | "B.C." => self.bc = named(s, raw, &["A.D.", "B.C."], false)? == 2,
            "AM" | "PM" | "A.M." | "P.M." => {
                self.clock12 = true;
                self.pm = named(
                    s,
                    raw,
                    if key.len() == 2 {
                        &["AM", "PM"]
                    } else {
                        &["A.M.", "P.M."]
                    },
                    false,
                )? == 2;
            }
            "TZ" | "OF" | "TZH" => self.zone(s, raw, minus, context)?,
            "Y,YYY" => {
                let a = number(s, raw, 1, false)?.0;
                *s = s.strip_prefix(',').ok_or_else(|| invalid(raw, s))?;
                let b = number(s, raw, 3, true)?.0;
                let year = i32::try_from(a * 1000 + b).map_err(|_| overflow(raw))?;
                set(&mut self.year, year.into(), raw)?;
                self.year_width = 4;
            }
            _ => {
                let width = match key {
                    "HH12" | "HH24" | "TZM" => 2,
                    "US" => 6,
                    "MS" | "IDDD" => 3,
                    "ID" => 1,
                    k if k.starts_with("FF") => (k.as_bytes()[2] - b'0') as usize,
                    _ => key.len(),
                };
                let (n, len) = number(s, raw, width, fixed)?;
                match key {
                    "YYYY" | "YYY" | "YY" | "Y" | "IYYY" | "IYY" | "IY" | "I" => {
                        self.year_width = width;
                        set(
                            &mut self.year,
                            if width < 4 && len < 4 {
                                partial_year(n)
                            } else {
                                n
                            },
                            raw,
                        )?;
                    }
                    "CC" => set(&mut self.century, n, raw)?,
                    "MM" => set(&mut self.month, n, raw)?,
                    "DD" => set(&mut self.day, n, raw)?,
                    "D" | "ID" => set(&mut self.weekday, n, raw)?,
                    "DDD" | "IDDD" => set(&mut self.ordinal, n, raw)?,
                    "J" => set(&mut self.julian, n, raw)?,
                    "W" => set(&mut self.month_week, n, raw)?,
                    "WW" | "IW" => set(&mut self.week, n, raw)?,
                    "Q" => {}
                    "HH" | "HH12" | "HH24" => {
                        self.clock12 = key != "HH24";
                        set(&mut self.hour, n, raw)?;
                    }
                    "MI" => set(&mut self.minute, n, raw)?,
                    "SS" => set(&mut self.second, n, raw)?,
                    "SSSS" | "SSSSS" => set(&mut self.seconds, n, raw)?,
                    "TZM" => set(&mut self.east_minutes, n, raw)?,
                    "MS" => set(
                        &mut self.ms,
                        n * 10_i64.pow(3usize.saturating_sub(len) as u32),
                        raw,
                    )?,
                    "US" | "FF1" | "FF2" | "FF3" | "FF4" | "FF5" | "FF6" => {
                        if key != "US" {
                            self.precision = Some(width as u8);
                        }
                        set(
                            &mut self.us,
                            n * 10_i64.pow(6usize.saturating_sub(len) as u32),
                            raw,
                        )?;
                    }
                    _ => {
                        return Err(SqlError::new(
                            "0A000",
                            format!("unsupported datetime field {raw}"),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn calendar(&self, input: &str) -> Result<i32> {
        let bad = || range(input);
        let mut year = self.year.unwrap_or(0);
        if let Some(cc) = self.century.filter(|_| self.year_width <= 2) {
            let part = year.rem_euclid(100);
            year = if cc > 0 {
                (cc - 1) * 100
                    + if part == 0 && self.year.is_some() {
                        100
                    } else {
                        part.max(1)
                    }
            } else {
                cc * 100 + part
            };
        }
        if year < 0 {
            year += 1;
        }
        if self.bc && self.year != Some(0) {
            year = 1 - year;
        }
        if !(-4713..=5_874_897).contains(&year) {
            return Err(bad());
        }
        let month = self.month.unwrap_or(1);
        let day = self
            .day
            .unwrap_or_else(|| self.month_week.map_or(1, |n| 1 + (n - 1) * 7));
        let jd = if let Some(j) = self.julian {
            j
        } else if self.iso == Some(true) && (self.week.is_some() || self.ordinal.is_some()) {
            let jan4 = date_to_julian(year, 1, 4);
            let monday = jan4 - jan4.rem_euclid(7);
            monday
                + self
                    .ordinal
                    .unwrap_or_else(|| (self.week.unwrap_or(1) - 1) * 7 + self.weekday.unwrap_or(1))
                - 1
        } else if let Some(ordinal) = self.ordinal.or_else(|| self.week.map(|n| 1 + (n - 1) * 7)) {
            let result = date_to_julian(year, 1, 1) + ordinal - 1;
            if ordinal < 1 || result >= date_to_julian(year + 1, 1, 1) {
                return Err(bad());
            }
            result
        } else {
            if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
                return Err(bad());
            }
            let result = date_to_julian(year, month, day);
            if result < 0 || julian_to_date(result) != (year, month, day) {
                return Err(bad());
            }
            result
        };
        let days = jd - EPOCH;
        if !(i64::from(date::MIN)..i64::from(date::END)).contains(&days) {
            return Err(bad());
        }
        Ok(days as i32)
    }

    fn finish(&self, input: &str, context: EvaluationContext, date_only: bool) -> Result<Value> {
        let days = self.calendar(input)?;
        if date_only {
            return Ok(Value::Date(days));
        }
        let total = self.seconds.unwrap_or(0);
        let mut h = self.hour.unwrap_or(total / 3600);
        let m = self.minute.unwrap_or(total / 60 % 60);
        let sec = self.second.unwrap_or(total % 60);
        if self.clock12 {
            if !(1..=12).contains(&h) {
                return Err(SqlError::new(
                    "22007",
                    format!("hour \"{h}\" is invalid for the 12-hour clock"),
                )
                .hint("Use the 24-hour clock, or give an hour between 1 and 12."));
            }
            h = h % 12 + if self.pm { 12 } else { 0 };
        }
        let micros = self.ms.unwrap_or(0) * 1000 + self.us.unwrap_or(0);
        if !(0..24).contains(&h)
            || !(0..60).contains(&m)
            || !(0..60).contains(&sec)
            || !(0..1_000_000).contains(&micros)
        {
            return Err(range(input));
        }
        let time = ((h * 60 + m) * 60 + sec) * 1_000_000 + micros;
        let local = date::to_timestamp(days)?
            .checked_add(time)
            .ok_or_else(|| range(input))?;
        let value = if let Some(abbrev) = &self.zone {
            if let Some(zone) = views::dynamic_zone(abbrev) {
                views::local_to_utc(zone, local)?
            } else {
                timestamptz::interpret(local, abbrev, context)?
            }
        } else {
            let mut zone = context.timezone;
            if self.east_hours.is_some() || self.east_minutes.is_some() {
                let h = self.east_hours.unwrap_or(0);
                let m = self.east_minutes.unwrap_or(0);
                if !(0..16).contains(&h) || !(0..60).contains(&m) {
                    return Err(range(input));
                }
                zone = TimeZone::Fixed(
                    (h * 3600 + m * 60) as i32 * if self.negative { -1 } else { 1 },
                );
            }
            timestamptz::from_timestamp(local, zone)?
        };
        Ok(Value::Timestamptz(timestamptz::round(
            value,
            self.precision,
        )?))
    }
}

pub(in crate::sql) fn parse(
    input: &str,
    mut mask: &str,
    context: EvaluationContext,
    date_only: bool,
) -> Result<Value> {
    if input.len() > MAX_BYTES || mask.len() > MAX_BYTES {
        return Err(limit());
    }
    let mut fields = Fields::default();
    let mut s = input;
    let mut exact = false;
    let mut quoted = false;
    let mut extra = 0i64;
    while !mask.is_empty() && !s.is_empty() {
        if !quoted {
            let fill = mask.starts_with("FM") || mask.starts_with("fm");
            if fill || mask.starts_with("TM") || mask.starts_with("tm") {
                mask = &mask[2..];
            }
            if let Some(key) = keyword(mask) {
                let raw = &mask[..key.len()];
                mask = &mask[key.len()..];
                if key == "FX" {
                    exact = true;
                    continue;
                }
                let ordinal = mask.starts_with("TH") || mask.starts_with("th");
                if ordinal {
                    mask = &mask[2..];
                }
                if !exact {
                    s = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
                }
                let minus = extra > 0 && input[..input.len() - s.len()].ends_with('-');
                let fixed = !fill && !ordinal && keyword(mask).is_some_and(numeric);
                fields.field(&mut s, key, raw, fixed, minus, context)?;
                if ordinal {
                    skip(&mut s);
                    skip(&mut s);
                }
                extra = 0;
                if !exact {
                    let start = s.len();
                    s = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
                    extra = (start - s.len()) as i64;
                }
                continue;
            }
        }
        if mask.starts_with('"') {
            quoted = !quoted;
            skip(&mut mask);
            continue;
        }
        if quoted && mask.starts_with('\\') || mask.starts_with("\\\"") {
            skip(&mut mask);
        }
        let Some(c) = mask.chars().next() else {
            break;
        };
        skip(&mut mask);
        if exact {
            skip(&mut s);
        } else if !quoted && (c.is_ascii_punctuation() || c.is_ascii_whitespace()) {
            if s.starts_with(|ch: char| ch.is_ascii_punctuation() || ch.is_ascii_whitespace()) {
                skip(&mut s);
            } else {
                extra -= 1;
            }
        } else if extra > 0 {
            extra -= 1;
        } else {
            skip(&mut s);
        }
    }
    fields.finish(input, context, date_only)
}
