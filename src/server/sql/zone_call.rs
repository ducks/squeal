mod calendar;
mod constructor;
mod timestamp;
use super::{
    bind::{self, Bound, Kind},
    discovery::Kind as Scalar,
    timezone::TimeZone,
    types::*,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operation {
    Setting,
    CurrentSchema,
    CurrentUser,
    Convert,
    Timestamp,
    AtTimestamp,
    Calendar(calendar::Function),
}

pub(super) fn bind(
    name: &str,
    mut args: Vec<Bound>,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    if matches!(
        name,
        "to_timestamp"
            | "make_date"
            | "make_interval"
            | "make_time"
            | "date_trunc"
            | "make_timestamp"
            | "make_timestamptz"
            | "date_bin"
            | "date_add"
            | "date_subtract"
    ) {
        return calendar::bind(name, args, position, context);
    }
    let invalid =
        || SqlError::new("42883", format!("unsupported function signature: {name}")).at(position);
    let text = |arg: &mut Bound| -> Result<()> {
        if !matches!(
            arg.ty,
            Type::Text | Type::Name | Type::Varchar(_) | Type::Unknown
        ) {
            return Err(invalid());
        }
        *arg = bind::coerce(arg.clone(), Type::Text)?;
        Ok(())
    };
    let (operation, ty) = match (name, args.as_mut_slice()) {
        ("current_schema", []) => (Operation::CurrentSchema, Type::Name),
        ("current_setting", [key]) => {
            text(key)?;
            (Operation::Setting, Type::Text)
        }
        ("timezone", [zones @ .., val]) if zones.len() <= 1 => {
            if let Some(zone) = zones
                .first_mut()
                .filter(|arg| arg.ty != Type::Scalar(Scalar::Interval))
            {
                text(zone)?;
            }
            let ty = match val.ty {
                Type::Timetz(_) => Type::Timetz(None),
                Type::TimeModified(_) | Type::Scalar(Scalar::Time) => Type::Timetz(None),
                Type::Timestamp(_) => Type::Timestamptz(None),
                Type::Timestamptz(_) => Type::Timestamp(None),
                Type::Unknown | Type::Date => {
                    *val =
                        bind::coerce_with_context(val.clone(), Type::Timestamptz(None), context)?;
                    Type::Timestamp(None)
                }
                _ => return Err(invalid()),
            };
            let operation = if matches!(ty, Type::Timetz(_)) {
                Operation::Convert
            } else {
                Operation::Timestamp
            };
            (operation, ty)
        }
        _ => return Err(invalid()),
    };
    Ok(Bound {
        kind: Kind::Zone(operation, args),
        ty,
        label: name.into(),
    })
}

fn offset(zone: TimeZone, context: EvaluationContext) -> Result<i32> {
    if zone == TimeZone::Utc {
        return Ok(0);
    }
    if let Some(east) = zone.fixed_offset() {
        return Ok(east);
    }
    let instant = context
        .transaction_timestamp
        .or(context.statement_timestamp)
        .ok_or_else(|| {
            SqlError::new("0A000", "named time zones require a transaction timestamp")
        })?;
    Ok(zone.offset(instant)?.0)
}

fn named(text: &str, context: EvaluationContext) -> Result<i32> {
    if let Some(zone) = TimeZone::from_name(text) {
        return offset(zone, context);
    }
    if let Some(east) = context
        .abbreviation_set
        .override_offset(text)
        .or_else(|| super::timetz::fixed_offset(text))
    {
        return Ok(east);
    }
    // POSIX zone names specify the displacement west of UTC.
    let upper = text.to_ascii_uppercase();
    if let Some(value) = upper
        .strip_prefix("UTC")
        .or_else(|| upper.strip_prefix("GMT"))
    {
        if value.is_empty() {
            return Ok(0);
        }
        if value.starts_with(['+', '-']) {
            return Ok(-(super::timestamptz::numeric_offset(value)? / 1_000_000) as i32);
        }
    }
    Err(SqlError::new("0A000", "unsupported time zone name"))
}

pub(super) fn optional_zone(arg: Option<&Value>, context: EvaluationContext) -> Result<TimeZone> {
    match arg {
        Some(Value::Text(name)) => timestamp::calendar_zone(name, context),
        None => Ok(context.timezone),
        _ => Err(SqlError::new("XX000", "invalid calendar zone operand")),
    }
}

pub(super) fn evaluate(
    op: Operation,
    args: &[Bound],
    row: &[Value],
    params: &[Value],
    ctx: EvaluationContext,
) -> Result<Value> {
    let values = args
        .iter()
        .map(|arg| bind::evaluate(arg, row, params, ctx))
        .collect::<Result<Vec<_>>>()?;
    if values.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    if matches!(op, Operation::Timestamp | Operation::AtTimestamp) {
        return timestamp::evaluate(&values, ctx);
    }
    if let Operation::Calendar(function) = op {
        return calendar::evaluate(function, &values, ctx);
    }
    if matches!(op, Operation::CurrentUser) {
        let oid = ctx.role_oid.unwrap_or(10);
        return ctx
            .relations
            .and_then(|r| r.role_oids.iter().find(|(_, id)| **id == oid))
            .map(|(name, _)| Value::Text(name.clone()))
            .ok_or_else(|| SqlError::new("0A000", "current user requires a session"));
    }
    if matches!(op, Operation::CurrentSchema) {
        if ctx.temp_namespace != 0
            && ctx
                .path_text
                .is_some_and(|p| p.split(',').next() == Some("pg_temp"))
        {
            return Ok(Value::Text(format!("pg_temp_{}", ctx.temp_namespace)));
        }
        return Ok(super::functions::explicit_schemas(ctx)
            .first()
            .map_or(Value::Null, |s| Value::Text((*s).into())));
    }
    if matches!(op, Operation::Setting) {
        if let [Value::Text(key)] = values.as_slice() {
            if let Some(value) = ctx.scans.value(&key.to_ascii_lowercase()) {
                return Ok(Value::Text(value));
            }
            if key.eq_ignore_ascii_case("transaction_read_only") {
                return Ok(Value::Text(
                    if ctx.txid.is_some_and(|t| t.read_only) {
                        "on"
                    } else {
                        "off"
                    }
                    .into(),
                ));
            }
            if key.eq_ignore_ascii_case("transaction_isolation") {
                return Ok(Value::Text(ctx.isolation.name().into()));
            }
            if key.eq_ignore_ascii_case("search_path") {
                let path = ctx
                    .path_text
                    .ok_or_else(|| SqlError::new("0A000", "search path requires a session"))?;
                return Ok(Value::Text(path.into()));
            }
            if key.eq_ignore_ascii_case("timezone") {
                return Ok(Value::Text(ctx.timezone.setting()));
            }
        }
        return Err(SqlError::new(
            "0A000",
            "unsupported current_setting parameter",
        ));
    }
    let invalid = || SqlError::new("XX000", "invalid time zone operands");
    let Some((value, zone)) = values.split_last() else {
        return Err(invalid());
    };
    let east = match zone {
        [] => offset(ctx.timezone, ctx)?,
        [Value::Text(s)] => named(s, ctx)?,
        [Value::Scalar(Scalar::Interval, s)] => super::clock_types::zone_offset(s)?,
        _ => return Err(invalid()),
    };
    let time = match value {
        Value::Timetz(t) => *t,
        Value::Scalar(Scalar::Time, text) => super::timetz::TimeTz {
            micros: super::clock_types::time::parse_parts(text, "time")?.micros as i64,
            east: offset(ctx.timezone, ctx)?,
        },
        _ => return Err(invalid()),
    };
    let micros = (time.micros + i64::from(east - time.east) * 1_000_000).rem_euclid(86_400_000_000);
    Ok(Value::Timetz(super::timetz::TimeTz { micros, east }))
}
