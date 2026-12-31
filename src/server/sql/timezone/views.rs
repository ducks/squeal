use super::*;
use crate::sql::{
    clock_types::format_clock,
    discovery::Kind,
    types::{EvaluationContext, Value},
};
use std::collections::BTreeMap;
type Rows = Vec<Vec<Value>>;
use jiff::tz::TimeZone as Zone;
type Zones = BTreeMap<&'static str, Entry>;
struct Entry {
    recorded: Zone,
    tail: Option<(i64, Zone)>,
    abbrevs: OnceLock<BTreeMap<String, Option<(i32, bool)>>>,
}
impl Entry {
    fn at(&self, now: Timestamp) -> &Zone {
        match &self.tail {
            Some((end, rule)) if now.as_second() > *end => rule,
            _ => &self.recorded,
        }
    }
    fn parse(name: &str, data: &[u8], end: i64) -> Result<Self> {
        if let Ok(recorded) = Zone::tzif(name, data) {
            return Ok(Self {
                recorded,
                tail: None,
                abbrevs: OnceLock::new(),
            });
        }
        // A boundary disagreement can make Jiff reject a valid TZif file.
        // Keep the explicit table and evaluate the footer independently.
        let invalid = || SqlError::new("22023", format!("invalid zone data for {name}"));
        let raw = data.strip_suffix(b"\n").ok_or_else(invalid)?;
        let split = raw.iter().rposition(|b| *b == b'\n').ok_or_else(invalid)?;
        let rule = std::str::from_utf8(&raw[split + 1..]).map_err(|_| invalid())?;
        let rule = Zone::posix(rule).map_err(|_| invalid())?;
        let mut table = raw[..=split].to_vec();
        table.push(b'\n');
        let recorded = Zone::tzif(name, &table).map_err(|_| invalid())?;
        Ok(Self {
            recorded,
            tail: Some((end, rule)),
            abbrevs: OnceLock::new(),
        })
    }
}

pub(in crate::sql) fn known(name: &str) -> Result<bool> {
    Ok(canonical(name)?.is_some())
}

pub(in crate::sql) fn canonical(name: &str) -> Result<Option<&'static str>> {
    Ok(zones()?
        .keys()
        .copied()
        .find(|zone| zone.eq_ignore_ascii_case(name)))
}

pub(super) fn at(name: &str, now: Timestamp) -> Result<&'static Zone> {
    Ok(lookup(name)?.at(now))
}

pub(in crate::sql) fn session_abbrev(zone: TimeZone, name: &str) -> Result<Option<&'static str>> {
    if name.is_empty() || name.len() > 10 || !name.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Ok(None);
    }
    let key = match zone {
        TimeZone::LosAngeles => "America/Los_Angeles",
        TimeZone::Named(key) => key,
        _ => return Ok(None),
    };
    let entry = lookup(key)?;
    // Include both the initial offset and historical abbreviations, even
    // those no longer used in the zone's modern rules.
    Ok(abbreviation_offsets(entry)
        .contains_key(&name.to_ascii_uppercase())
        .then_some(key))
}

// An abbreviation has a fixed meaning only if its displacement and DST
// status agree at every occurrence. Variable abbreviations use the entire
// referenced zone for calendar operations.
fn abbreviation_offsets(entry: &Entry) -> &BTreeMap<String, Option<(i32, bool)>> {
    entry.abbrevs.get_or_init(|| {
        let cutoff = Timestamp::from_second(13_569_465_600).unwrap(); // 2400-01-01 UTC
        let mut values = BTreeMap::new();
        let first = entry.recorded.to_offset_info(Timestamp::MIN);
        values.insert(
            first.abbreviation().to_string(),
            Some((first.offset().seconds(), first.dst().is_dst())),
        );
        for t in entry
            .recorded
            .following(Timestamp::MIN)
            .take_while(|t| t.timestamp() <= cutoff)
        {
            let current = Some((t.offset().seconds(), t.dst().is_dst()));
            let known = values
                .entry(t.abbreviation().to_string())
                .or_insert(current);
            if *known != current {
                *known = None;
            }
        }
        values
    })
}

pub(in crate::sql) fn session_calendar_zone(
    zone: TimeZone,
    name: &str,
) -> Result<Option<TimeZone>> {
    let Some(key) = session_abbrev(zone, name)? else {
        return Ok(None);
    };
    let offsets = abbreviation_offsets(lookup(key)?);
    Ok(Some(match offsets[&name.to_ascii_uppercase()] {
        Some((east, _)) => TimeZone::Fixed(east),
        None => zone,
    }))
}

pub(in crate::sql) fn dynamic_zone(name: &str) -> Option<&'static str> {
    static ABBREVS: OnceLock<BTreeMap<&'static str, &'static str>> = OnceLock::new();
    if name.len() > 10 {
        return None;
    }
    ABBREVS
        .get_or_init(|| {
            include_str!("../../../../data/timezone/abbreviations.txt")
                .lines()
                .filter_map(|line| {
                    let mut fields = line.split_whitespace();
                    let (set, abbr, value) = (fields.next()?, fields.next()?, fields.next()?);
                    (set == "Default" && value.contains('/')).then_some((abbr, value))
                })
                .collect()
        })
        .get(name.to_ascii_uppercase().as_str())
        .copied()
}

fn lookup(name: &str) -> Result<&'static Entry> {
    let key = dynamic_zone(name).unwrap_or(name);
    if let Some(entry) = zones()?.get(key) {
        return Ok(entry);
    }
    zones()?
        .iter()
        .find_map(|(n, entry)| n.eq_ignore_ascii_case(key).then_some(entry))
        .ok_or_else(|| SqlError::new("22023", format!("time zone \"{name}\" not recognized")))
}

pub(in crate::sql) fn offset_at(name: &str, value: i64) -> Result<i32> {
    offset_for(name, value, dynamic_zone(name).map(|_| name))
}

pub(in crate::sql) fn offset_for(name: &str, value: i64, abbrev: Option<&str>) -> Result<i32> {
    let now = instant(value - cycle(value))?;
    let entry = lookup(name)?;
    let zone = entry.at(now);
    let current = zone.to_offset_info(now);
    if let Some(name) = abbrev.filter(|abbr| !current.abbreviation().eq_ignore_ascii_case(abbr)) {
        // Prefer the most recent prior meaning, then the first future one.
        if let Some((east, _)) = meanings(&entry.recorded, now).get(&name.to_ascii_uppercase()) {
            return Ok(*east);
        }
        if let Some(t) = entry
            .recorded
            .following(now)
            .find(|t| t.abbreviation().eq_ignore_ascii_case(name))
        {
            return Ok(t.offset().seconds());
        }
    }
    Ok(current.offset().seconds())
}

pub(in crate::sql) fn local_to_utc(name: &str, wall: i64) -> Result<i64> {
    let entry = lookup(name)?;
    let delta = cycle(wall);
    let local = instant(wall - delta)?;
    let utc = convert_local(entry.at(local), local, delta)?;
    // Resolve a dynamic abbreviation at the candidate instant. During a
    // gap this may differ from the zone's pre-transition offset.
    if dynamic_zone(name).is_some() {
        return TimeZone::Fixed(offset_at(name, utc)?).local_to_utc(wall);
    }
    Ok(utc)
}

pub(in crate::sql) fn posix_to_utc(zone: &Zone, wall: i64) -> Result<i64> {
    let delta = cycle(wall);
    convert_local(zone, instant(wall - delta)?, delta)
}

fn convert_local(zone: &Zone, local: Timestamp, delta: i64) -> Result<i64> {
    let civil = Zone::UTC.to_datetime(local);
    // Gaps use the pre-transition offset and overlaps the post-transition
    // offset, both corresponding to the later possible instant.
    let utc = zone
        .to_ambiguous_timestamp(civil)
        .later()
        .map_err(|_| SqlError::new("22008", "timestamp out of range"))?;
    (utc.as_microsecond() - UNIX_EPOCH_MICROS)
        .checked_add(delta)
        .ok_or_else(|| SqlError::new("22008", "timestamp out of range"))
}

fn zones() -> Result<&'static Zones> {
    static MAP: OnceLock<Result<Zones>> = OnceLock::new();
    MAP.get_or_init(|| {
        let packed = include_bytes!("../../../../data/timezone/zones.tzif");
        include_str!("../../../../data/timezone/zones.index")
            .lines()
            .map(|line| {
                let mut fields = line.split_whitespace();
                let name = fields.next().unwrap();
                let start: usize = fields.next().unwrap().parse().unwrap();
                let end: usize = fields.next().unwrap().parse().unwrap();
                let last: i64 = fields.next().unwrap().parse().unwrap();
                Ok((name, Entry::parse(name, &packed[start..end], last)?))
            })
            .collect()
    })
    .as_ref()
    .map_err(Clone::clone)
}

fn offset(seconds: i32) -> Value {
    Value::Scalar(
        Kind::Interval,
        format_clock(i128::from(seconds) * 1_000_000),
    )
}

// Prefer the latest meaning at or before the transaction, including the
// initial zone type before the first recorded transition.
fn meanings(zone: &jiff::tz::TimeZone, now: Timestamp) -> BTreeMap<String, (i32, bool)> {
    let mut values = BTreeMap::new();
    let start = zone.to_offset_info(Timestamp::MIN);
    values.insert(
        start.abbreviation().to_string(),
        (start.offset().seconds(), start.dst().is_dst()),
    );
    for t in zone
        .following(Timestamp::MIN)
        .take_while(|t| t.timestamp() <= now)
    {
        values.insert(
            t.abbreviation().to_string(),
            (t.offset().seconds(), t.dst().is_dst()),
        );
    }
    let current = zone.to_offset_info(now);
    values.insert(
        current.abbreviation().to_string(),
        (current.offset().seconds(), current.dst().is_dst()),
    );
    values
}

pub(in crate::sql) fn rows(context: EvaluationContext, group: &str) -> Result<(Rows, Rows)> {
    let now = instant(
        context
            .transaction_timestamp
            .or(context.statement_timestamp)
            .ok_or_else(|| SqlError::new("0A000", "zone views need a statement timestamp"))?,
    )?;
    let zones = zones()?;
    let names = zones
        .iter()
        .map(|(name, zone)| {
            let info = zone.at(now).to_offset_info(now);
            vec![
                Value::Text((*name).into()),
                Value::Text(info.abbreviation().into()),
                offset(info.offset().seconds()),
                Value::Bool(info.dst().is_dst()),
            ]
        })
        .collect();
    let mut values = BTreeMap::new();
    for line in include_str!("../../../../data/timezone/abbreviations.txt").lines() {
        let mut fields = line.split_whitespace();
        let set = fields.next().unwrap();
        if set != "Default" && set != group {
            continue;
        }
        let name = fields.next().unwrap();
        let spec = fields.next().unwrap();
        let entry = if let Ok(seconds) = spec.parse::<i32>() {
            (seconds, fields.next() == Some("D"))
        } else {
            let zone = zones[spec].at(now);
            let current = zone.to_offset_info(now);
            meanings(zone, now)
                .get(name)
                .copied()
                .unwrap_or((current.offset().seconds(), current.dst().is_dst()))
        };
        values.insert(name.to_string(), entry);
    }
    let rules;
    let local = match context.timezone {
        TimeZone::Rules(_) => {
            rules = context.timezone.rules()?;
            &rules
        }
        TimeZone::Utc | TimeZone::Fixed(_) | TimeZone::Posix { .. } => &jiff::tz::TimeZone::UTC,
        TimeZone::LosAngeles => los_angeles(),
        TimeZone::Named(name) => at(name, now)?,
    };
    for (name, entry) in meanings(local, now) {
        if name.bytes().all(|c| c.is_ascii_uppercase()) {
            values.insert(name, entry);
        }
    }
    let abbrevs = values
        .into_iter()
        .map(|(name, (seconds, dst))| vec![Value::Text(name), offset(seconds), Value::Bool(dst)])
        .collect();
    Ok((names, abbrevs))
}
