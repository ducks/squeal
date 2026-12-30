//! ISO 8601 duration input. Calendar fields retain separate overflow bounds
//! until years and months are combined, as in PostgreSQL's DecodeISO8601Interval.
use super::{
    DAY, HOUR, Interval, MINUTE, Result, SECOND, SqlError, fractional_micros, overflow, syntax,
};

#[derive(Default)]
struct Fields {
    years: i32,
    months: i32,
    days: i32,
    micros: i64,
}

fn add(field: &mut i32, n: i128) -> Result<()> {
    *field = field
        .checked_add(i32::try_from(n).map_err(|_| overflow())?)
        .ok_or_else(overflow)?;
    Ok(())
}

impl Fields {
    fn elapsed(&mut self, whole: i128, fraction: f64, scale: i128) -> Result<()> {
        let integral = i64::try_from(whole * scale).map_err(|_| overflow())?;
        let extra = fractional_micros(fraction, scale);
        self.micros = self
            .micros
            .checked_add(integral)
            .and_then(|n| n.checked_add(extra))
            .ok_or_else(overflow)?;
        Ok(())
    }

    fn apply(&mut self, unit: u8, whole: i128, fraction: f64) -> Result<()> {
        match unit {
            b'y' => {
                add(&mut self.years, whole)?;
                add(&mut self.months, (fraction * 12.).round_ties_even() as i128)
            }
            b'm' | b'w' | b'd' => {
                let days = match unit {
                    b'm' => {
                        add(&mut self.months, whole)?;
                        fraction * 30.
                    }
                    b'w' => {
                        add(&mut self.days, whole * 7)?;
                        fraction * 7.
                    }
                    _ => {
                        add(&mut self.days, whole)?;
                        fraction
                    }
                };
                add(&mut self.days, days as i128)?;
                self.elapsed(0, days.fract(), DAY)
            }
            b'h' => self.elapsed(whole, fraction, HOUR),
            b'M' => self.elapsed(whole, fraction, MINUTE),
            b's' => self.elapsed(whole, fraction, SECOND),
            _ => Err(syntax()),
        }
    }

    fn group(&mut self, mut text: &str, time: bool) -> Result<()> {
        let (units, separator, width) = if time {
            (b"hMs", ':', 6)
        } else {
            (b"ymd", '-', 8)
        };
        let mut first = true;
        while !text.is_empty() {
            let digits = text
                .strip_prefix('-')
                .unwrap_or(text)
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            let (whole, fraction) = number(&mut text)?;
            if first && text.is_empty() && digits == width {
                self.apply(units[0], whole / 10000, 0.)?;
                self.apply(units[1], whole / 100 % 100, 0.)?;
                self.apply(units[2], whole % 100, 0.)?;
                // The compact clock's fractional part scales by one microsecond.
                return self.elapsed(0, fraction, if time { 1 } else { DAY });
            }
            if first && (text.is_empty() || text.starts_with(separator)) {
                self.apply(units[0], whole, fraction)?;
                for &unit in &units[1..] {
                    if text.is_empty() {
                        break;
                    }
                    text = text.strip_prefix(separator).ok_or_else(syntax)?;
                    let (whole, fraction) = number(&mut text)?;
                    self.apply(unit, whole, fraction)?;
                }
                return if text.is_empty() {
                    Ok(())
                } else {
                    Err(syntax())
                };
            }
            let unit = match (time, text.as_bytes().first().copied()) {
                (false, Some(u @ (b'y' | b'm' | b'w' | b'd')))
                | (true, Some(u @ (b'h' | b's'))) => u,
                (true, Some(b'm')) => b'M',
                _ => return Err(syntax()),
            };
            self.apply(unit, whole, fraction)?;
            text = &text[1..];
            first = false;
        }
        Ok(())
    }
}

// ISO fields use floating-point input (including decimal exponents). Keep
// the integer part separate before multiplying by the unit's scale.
fn number(text: &mut &str) -> Result<(i128, f64)> {
    let mut rest = text.strip_prefix('-').unwrap_or(text);
    let digits = |c: char| c.is_ascii_digit();
    rest = rest.trim_start_matches(digits);
    if let Some(after) = rest.strip_prefix('.') {
        rest = after.trim_start_matches(digits);
    }
    if let Some(after) = rest.strip_prefix('e') {
        rest = after
            .strip_prefix(['+', '-'])
            .unwrap_or(after)
            .trim_start_matches(digits);
    }
    let raw = &text[..text.len() - rest.len()];
    let n = raw.parse::<f64>().map_err(|_| syntax())?;
    if !n.is_finite() || n.is_subnormal() {
        return Err(syntax());
    }
    if n.abs() > 1e15 {
        return Err(overflow());
    }
    *text = rest;
    Ok((n as i128, n.fract()))
}

pub(super) fn parse(text: &str) -> Result<Interval> {
    if text.is_empty() {
        return Err(syntax());
    }
    let (date, time) = text.split_once('t').unwrap_or((text, ""));
    let mut fields = Fields::default();
    fields.group(date, false)?;
    fields.group(time, true)?;
    let months = i128::from(fields.years) * 12 + i128::from(fields.months);
    i32::try_from(months).map_err(|_| SqlError::new("22008", "interval out of range"))?;
    Ok(Interval {
        months,
        days: fields.days.into(),
        micros: fields.micros.into(),
    })
}
