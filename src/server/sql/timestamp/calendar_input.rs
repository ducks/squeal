//! Shared calendar input. A timestamp without time zone must validate
//! a supplied zone even though that does not shift the wall clock.
use super::*;
use crate::sql::{date, timestamptz, timetz, timezone};

fn validate_zone(zone: &str, original: &str, context: EvaluationContext) -> Result<()> {
    if zone.is_empty() {
        return Ok(());
    }
    if let Some(i) = zone.find(['+', '-']) {
        let prefix = &zone[..i];
        if prefix.is_empty()
            || timetz::fixed_offset(prefix).is_some()
            || matches!(prefix, "GMT" | "UTC")
        {
            return timestamptz::numeric_offset(&zone[i..])
                .map(|_| ())
                .map_err(|e| {
                    if e.code == "22009" {
                        SqlError::new(
                            "22009",
                            format!("time zone displacement out of range: \"{original}\""),
                        )
                    } else {
                        e
                    }
                });
        }
    }
    if matches!(zone, "Z" | "ZULU" | "UTC" | "GMT")
        || timetz::fixed_offset(zone).is_some()
        || timezone::views::dynamic_zone(zone).is_some()
        || timezone::views::session_abbrev(context.timezone, zone)?.is_some()
        || timezone::views::known(zone)?
    {
        return Ok(());
    }
    Err(SqlError::new(
        "22023",
        format!("time zone \"{}\" not recognized", zone.to_ascii_lowercase()),
    ))
}

pub(in crate::sql) fn decode(
    original: &str,
    context: EvaluationContext,
    zoned: bool,
) -> Result<i64> {
    let typename = if zoned {
        "timestamp with time zone"
    } else {
        "timestamp"
    };
    let syntax = || {
        SqlError::new(
            "22007",
            format!("invalid input syntax for type {typename}: \"{original}\""),
        )
    };
    let field = || {
        SqlError::new(
            "22008",
            format!("date/time field value out of range: \"{original}\""),
        )
    };
    let range = || SqlError::new("22008", format!("timestamp out of range: \"{original}\""));
    if original.len() > 4096 {
        return Err(SqlError::new("54000", "timestamp input too long"));
    }
    let mut text = original.trim_matches(whitespace).to_ascii_uppercase();
    if let Some(i) = text.find('T').filter(|&i| {
        i > 0
            && text.as_bytes()[i - 1].is_ascii_digit()
            && text.as_bytes().get(i + 1).is_some_and(u8::is_ascii_digit)
    }) {
        text.replace_range(i..i + 1, " ");
    }
    // A plus sign starts a displacement even without a space. A third
    // hyphen belongs to the date token and is a syntax error.
    if let Some((date, _)) = text.split_once('+').filter(|(date, _)| {
        zoned
            && date.split('-').count() == 3
            && date.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    }) {
        text.insert(date.len(), ' ');
    }
    let mut tokens: Vec<_> = text.split_ascii_whitespace().collect();
    if tokens.is_empty() || tokens.len() > 10 {
        return Err(syntax());
    }
    // Special timestamps consume all calendar and clock fields.
    if tokens
        .iter()
        .any(|s| matches!(*s, "EPOCH" | "INFINITY" | "+INFINITY" | "-INFINITY"))
    {
        return Err(syntax());
    }
    let dst = tokens.last() == Some(&"DST");
    if dst {
        tokens.pop();
        if tokens.is_empty() {
            return Err(syntax());
        }
    }
    if matches!(
        tokens[0],
        "SUN" | "MON" | "TUE" | "WED" | "THU" | "FRI" | "SAT"
    ) {
        tokens.remove(0);
    }
    let mut zone = "";
    let mut clock = None;
    let mut meridian = None;
    let mut julian_clock = None;
    let mut dates = Vec::new();
    for (i, word) in tokens.iter().copied().enumerate() {
        if word == "T" {
            if i == 0
                || !tokens
                    .get(i + 1)
                    .is_some_and(|next| next.as_bytes().first().is_some_and(u8::is_ascii_digit))
            {
                return Err(syntax());
            }
        } else if word == "ALLBALLS" {
            if clock.replace("00:00:00").is_some() || !zone.is_empty() {
                return Err(syntax());
            }
            zone = "+00";
        } else if word.starts_with('J') && word.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
            let mut day = word;
            if let Some(n) = word.find(['+', '-']) {
                if !zone.is_empty() {
                    return Err(syntax());
                }
                (day, zone) = word.split_at(n);
            }
            if let Some((integer, fraction)) = day.split_once('.') {
                if fraction.is_empty() || !fraction.bytes().all(|c| c.is_ascii_digit()) {
                    return Err(syntax());
                }
                let part = format!("0.{fraction}")
                    .parse::<f64>()
                    .map_err(|_| syntax())?;
                // PostgreSQL casts the day fraction to integral microseconds.
                julian_clock = Some((part * DAY as f64) as i64);
                day = integer;
            }
            dates.push(day);
        } else if word == "AM" || word == "PM" {
            if meridian.replace(word).is_some() {
                return Err(syntax());
            }
        } else if word.starts_with(['-', '+'])
            || (i > 0
                && (i + 1 == tokens.len()
                    || zoned && matches!(tokens.get(i + 1), Some(&"BC" | &"AD"))
                    || zoned
                        && clock.is_some()
                        && tokens.get(i + 1).is_some_and(|year| {
                            year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit())
                        }))
                && !matches!(word, "BC" | "AD")
                && word.starts_with(|c: char| c.is_ascii_alphabetic())
                && (word.contains('/')
                    || word.contains(['+', '-'])
                    || timetz::fixed_offset(word).is_some()
                    || timezone::views::dynamic_zone(word).is_some()
                    || timezone::views::session_abbrev(context.timezone, word)?.is_some()
                    || matches!(word, "ZULU" | "GMT" | "UTC" | "Z")))
        {
            if !zone.is_empty() {
                return Err(syntax());
            }
            zone = word;
        } else if word.contains(':')
            // A compact six-digit time is only possible after a complete
            // date. Otherwise the field may be a six-digit year.
            || (i > 0 && clock.is_none() && dates.len()!=2 && compact_time(word))
        {
            let mut time = word;
            if let Some(n) = word.find(['+', '-', 'Z']) {
                if !zone.is_empty() {
                    return Err(syntax());
                }
                (time, zone) = word.split_at(n);
            }
            if time.ends_with("PM") || time.ends_with("AM") {
                if meridian.replace(&time[time.len() - 2..]).is_some() {
                    return Err(syntax());
                }
                time = &time[..time.len() - 2];
            }
            if clock.replace(time).is_some() {
                return Err(syntax());
            }
        } else {
            dates.push(word);
        }
    }
    let daylight_zone = if dst {
        let standard = context
            .abbreviation_set
            .override_offset(zone)
            .or_else(|| timetz::fixed_offset(zone))
            .ok_or_else(syntax)?;
        Some(timezone::TimeZone::Fixed(standard + 3600))
    } else {
        None
    };
    validate_zone(zone, original, context)?;
    let mut calendar = dates.join(" ");
    if zoned && calendar == "NOW" {
        if clock.is_some() || meridian.is_some() || !zone.is_empty() {
            return Err(syntax());
        }
        let now = context.transaction_timestamp.ok_or_else(unsupported)?;
        timestamptz::validate_input(now)?;
        return Ok(now);
    }
    if calendar == "NOW" && clock.is_none() && meridian.is_none() {
        return timestamptz::to_timestamp(
            context.transaction_timestamp.ok_or_else(unsupported)?,
            context.timezone,
        );
    }
    if calendar.is_ascii()
        && calendar.len() == 7
        && calendar[..2].bytes().all(|b| b.is_ascii_digit())
        && calendar[2..5].bytes().all(|b| b.is_ascii_alphabetic())
        && calendar[5..].bytes().all(|b| b.is_ascii_digit())
    {
        calendar = format!("{}-{}-{}", &calendar[..2], &calendar[2..5], &calendar[5..]);
    }
    let date = if zoned {
        date::zoned_input_day(&calendar, context)
    } else {
        date::input_with_context(&calendar, context)
    }
    .map_err(|e| match e.code {
        "22008" if e.message.starts_with("date out of range") => range(),
        "22008" => SqlError {
            hint: e.hint,
            ..field()
        },
        "22007" => syntax(),
        _ => e,
    })?;
    if matches!(date, i32::MIN | i32::MAX) {
        return Err(syntax());
    }
    let finish = |micros| {
        let local = i64::from(date)
            .checked_mul(DAY)
            .and_then(|v| v.checked_add(micros))
            .ok_or_else(range)?;
        if zoned {
            // Permit one day's displacement at either end while resolving
            // the wall time. The resulting instant must satisfy UTC bounds.
            if !(MIN_TIMESTAMP - DAY..END_TIMESTAMP + DAY).contains(&local) {
                return Err(range());
            }
            match daylight_zone {
                Some(zone) => timestamptz::from_timestamp(local, zone),
                None => timestamptz::interpret(local, zone, context),
            }
            .map_err(|e| if e.code == "22008" { range() } else { e })
        } else if (MIN_TIMESTAMP..END_TIMESTAMP).contains(&local) {
            Ok(local)
        } else {
            Err(range())
        }
    };
    if let Some(micros) = julian_clock {
        if clock.is_some() || meridian.is_some() {
            return Err(syntax());
        }
        return finish(micros);
    }
    let mut time = clock.map(str::to_owned);
    if let Some(t) = time.as_mut() {
        if compact_time(t) {
            t.insert(4, ':');
            t.insert(2, ':');
        }
        if let Some((_, f)) = t.split_once('.').filter(|(_, f)| f.len() > 6) {
            if !f.bytes().all(|b| b.is_ascii_digit()) {
                return Err(syntax());
            }
            let rounded = (format!("0.{f}").parse::<f64>().map_err(|_| syntax())? * 1e6)
                .round_ties_even() as i64;
            t.truncate(t.len() - f.len() - 1);
            let base = parse_time(Some(t), syntax, field)?;
            let micros = adjust(base, meridian, field)? + rounded;
            if micros > DAY {
                return Err(field());
            }
            return finish(micros);
        }
    } else if meridian.is_some() {
        return Err(syntax());
    }
    let micros = adjust(parse_time(time.as_deref(), syntax, field)?, meridian, field)?;
    finish(micros)
}

fn compact_time(word: &str) -> bool {
    let end = word.find(['.', '+', '-', 'Z']).unwrap_or(word.len());
    end == 6 && word[..end].bytes().all(|b| b.is_ascii_digit())
}

fn adjust(mut time: i64, meridian: Option<&str>, field: impl Fn() -> SqlError) -> Result<i64> {
    if let Some(m) = meridian {
        if time >= 13 * 3600 * SECOND {
            return Err(field());
        }
        time %= DAY / 2;
        if m == "PM" {
            time += DAY / 2;
        }
    }
    Ok(time)
}
