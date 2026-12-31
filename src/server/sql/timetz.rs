use super::{clock::MessageTime, clock_types, timezone, types::*};
use std::{cmp::Ordering, sync::OnceLock};

const SECOND: i64 = 1_000_000;
const DAY: i64 = 86_400 * SECOND;
const OFFSETS: &str = include_str!("../../../data/timezone/time-offsets.txt");

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeTz {
    pub micros: i64,
    pub east: i32,
}

impl Ord for TimeTz {
    fn cmp(&self, other: &Self) -> Ordering {
        // PostgreSQL compares unwrapped UTC clocks, then seconds west.
        let utc = |v: &Self| i128::from(v.micros) - i128::from(v.east) * i128::from(SECOND);
        utc(self)
            .cmp(&utc(other))
            .then_with(|| other.east.cmp(&self.east))
    }
}
impl PartialOrd for TimeTz {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl TimeTz {
    pub fn valid(self, p: Option<u8>) -> bool {
        self.round(p).is_ok_and(|v| v == self)
    }
    pub fn round(self, p: Option<u8>) -> Result<Self> {
        if !(0..=DAY).contains(&self.micros) {
            return Err(SqlError::new("22008", "time out of range"));
        }
        if self.east.unsigned_abs() >= 16 * 3600 {
            return Err(SqlError::new(
                "22009",
                "time zone displacement out of range",
            ));
        }
        let micros = super::timestamp::round(self.micros, p)?;
        Ok(Self { micros, ..self })
    }
    pub fn output(self) -> String {
        let clock = clock_types::format_clock(i128::from(self.micros));
        let sign = if self.east < 0 { "-" } else { "+" };
        let s = self.east.unsigned_abs();
        let mut result = format!("{clock}{sign}{:02}", s / 3600);
        if s % 3600 != 0 {
            result.push_str(&format!(":{:02}", s / 60 % 60));
        }
        if s % 60 != 0 {
            result.push_str(&format!(":{:02}", s % 60));
        }
        result
    }
}

fn new_york() -> &'static jiff::tz::TimeZone {
    static ZONE: OnceLock<jiff::tz::TimeZone> = OnceLock::new();
    ZONE.get_or_init(|| {
        jiff::tz::TimeZone::tzif(
            "America/New_York",
            include_bytes!("../../../data/timezone/New_York"),
        )
        .expect("checked, pinned New York TZif data")
    })
}

pub(super) fn fixed_offset(name: &str) -> Option<i32> {
    OFFSETS.lines().find_map(|line| {
        let (zone, offset) = line.split_once(' ')?;
        if zone.eq_ignore_ascii_case(name) {
            offset.parse().ok()
        } else {
            None
        }
    })
}

fn local_offset(
    zone: &str,
    date: Option<i64>,
    micros: i64,
    context: EvaluationContext,
) -> Result<i32> {
    if let Some(east) = context
        .abbreviation_set
        .override_offset(zone)
        .or_else(|| fixed_offset(zone))
    {
        return Ok(east);
    }
    if let ("", Some(east)) = (zone, context.timezone.fixed_offset()) {
        return Ok(east);
    }
    let tz = match zone {
        "" if context.timezone == timezone::TimeZone::Utc => return Ok(0),
        "" if matches!(
            context.timezone,
            timezone::TimeZone::Named(_) | timezone::TimeZone::Rules(_)
        ) =>
        {
            None
        }
        "" | "america/los_angeles" => Some(timezone::los_angeles()),
        "america/new_york" => Some(new_york()),
        _ => {
            return Err(SqlError::new(
                "0A000",
                format!("unsupported timetz zone: {zone}"),
            ));
        }
    };
    let range = || SqlError::new("0A000", "time outside timezone conversion range");
    let midnight = match date {
        Some(date) => date,
        None => {
            let now = match context
                .transaction_timestamp
                .or(context.statement_timestamp)
            {
                Some(t) => t,
                None => MessageTime::now()?.micros(),
            };
            super::timestamptz::to_timestamp(now, context.timezone)?.div_euclid(DAY) * DAY
        }
    };
    let wall = midnight.checked_add(micros).ok_or_else(range)?;
    let Some(tz) = tz else {
        return Ok(((wall - context.timezone.local_to_utc(wall)?) / 1_000_000) as i32);
    };
    let local = timezone::instant(wall)?;
    let civil = jiff::tz::TimeZone::UTC.to_datetime(local);
    let instant = tz
        .to_ambiguous_timestamp(civil)
        .later()
        .map_err(|_| range())?;
    // A gap resolves to the later instant using the pre-transition offset.
    Ok((local.as_second() - instant.as_second()) as i32)
}

pub fn input(original: &str, p: Option<u8>, context: EvaluationContext) -> Result<TimeTz> {
    if original.len() > 1024 {
        return Err(SqlError::new("54000", "time input limit exceeded"));
    }
    if original.trim_ascii().eq_ignore_ascii_case("now") {
        return current(context)?.round(p);
    }
    let parsed = clock_types::time::parse_parts(original, "time with time zone")?;
    let micros = parsed.micros as i64;
    let east = match parsed.offset {
        Some(offset) => offset,
        None => local_offset(&parsed.zone, parsed.date, micros, context)?,
    };
    TimeTz { micros, east }.round(p)
}

pub(super) fn validate_cast(source: Type, target: Type) -> Result<()> {
    if !matches!(source, Type::Timetz(_)) && !matches!(target, Type::Timetz(_)) {
        return Ok(());
    }
    match (source, target) {
        (Type::Timetz(_), Type::Scalar(super::discovery::Kind::Time) | Type::TimeModified(_))
        | (Type::Timestamptz(_), Type::Timetz(_))
        | (Type::Timetz(_), Type::Timetz(_) | Type::Text | Type::Name | Type::Varchar(_))
        | (
            Type::Unknown | Type::Text | Type::Cstring | Type::Name | Type::Varchar(_),
            Type::Timetz(_),
        ) => Ok(()),
        _ => Err(SqlError::new(
            "42846",
            format!(
                "cannot cast type {} to {}",
                source.display_name(),
                target.display_name()
            ),
        )),
    }
}

pub(super) fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    validate_cast(source, target)?;
    match (value, target) {
        (Value::Null, _) => Ok(Value::Null),
        (Value::Text(s), Type::Timetz(p)) => Ok(Value::Timetz(input(&s, p, context)?)),
        (Value::Timetz(v), Type::Timetz(p)) => Ok(Value::Timetz(v.round(p)?)),
        (Value::Timetz(v), _) => cast_context(
            Value::Text(v.output()),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("XX000", "invalid timetz conversion")),
    }
}

pub(super) fn from_instant(
    value: Value,
    target: Type,
    context: EvaluationContext,
) -> Result<Value> {
    let instant = match value {
        Value::Null | Value::Timestamptz(i64::MIN | i64::MAX) => return Ok(Value::Null),
        Value::Timestamptz(v) => v,
        _ => return Err(SqlError::new("XX000", "invalid timestamp conversion")),
    };
    let TimeTz { micros, east } = local_clock(instant, context.timezone)?;
    if let Type::Timetz(p) = target {
        return Ok(Value::Timetz(TimeTz { micros, east }.round(p)?));
    }
    let micros = super::timestamp::round(micros, target.typmod().try_into().ok())?;
    Ok(Value::Scalar(
        super::discovery::Kind::Time,
        clock_types::format_clock(i128::from(micros)),
    ))
}

pub(super) fn current(context: EvaluationContext) -> Result<TimeTz> {
    let instant = context
        .transaction_timestamp
        .ok_or_else(|| SqlError::new("0A000", "relative time requires transaction time"))?;
    local_clock(instant, context.timezone)
}

fn local_clock(instant: i64, zone: timezone::TimeZone) -> Result<TimeTz> {
    let east = zone.offset(instant)?.0;
    // Reduce before adding the displacement to avoid overflowing at the timestamp boundary.
    let micros = (instant.rem_euclid(DAY) + i64::from(east) * SECOND).rem_euclid(DAY);
    Ok(TimeTz { micros, east })
}
