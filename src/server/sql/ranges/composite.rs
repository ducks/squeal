//! Homogeneous int4 records can be decoded during recovery before the full
//! catalog is available. The registry checks the named descriptor separately.
use crate::sql::{
    bind::{self, Bound, Kind},
    integer, record,
    types::*,
};

pub(super) fn endpoint(arg: Bound, id: u32, context: BindingContext) -> Result<Bound> {
    let desc = context
        .enums
        .and_then(|reg| reg.base.composites.get(&id))
        .ok_or_else(|| SqlError::new("42704", "unknown composite type"))?;
    let invalid = || SqlError::new("42846", "cannot cast record to range subtype");
    let ty = Type::Composite(id);
    if arg.ty == ty {
        return Ok(arg);
    }
    let kind = match arg.kind {
        Kind::Row(fields) if arg.ty == Type::Record && fields.len() == desc.len() => Kind::Row(
            fields
                .into_iter()
                .zip(desc)
                .map(|(field, (name, target))| {
                    if !matches!(field.ty, Type::Int2 | Type::Int4 | Type::Unknown) {
                        return Err(invalid());
                    }
                    let mut value = bind::coerce_with_context(field, *target, context)?;
                    value.label.clone_from(name);
                    Ok(value)
                })
                .collect::<Result<_>>()?,
        ),
        Kind::Literal(Value::Null) if arg.ty == Type::Unknown => Kind::Literal(Value::Null),
        Kind::Literal(Value::Text(text)) if arg.ty == Type::Unknown => {
            Kind::Literal(input(&text, desc.len() as u8)?)
        }
        _ => return Err(invalid()),
    };
    Ok(Bound {
        ty,
        label: arg.label,
        kind,
    })
}

pub(super) fn input(text: &str, width: u8) -> Result<Value> {
    let malformed = || SqlError::new("22P02", "malformed record literal");
    let inner = text
        .trim_ascii()
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .ok_or_else(malformed)?;
    if inner.contains(['"', '\\']) {
        return Err(SqlError::new(
            "0A000",
            "escaped integer composite fields are unsupported",
        ));
    }
    let mut parts = inner.split(',');
    let record = record::build(
        (0..width).map(|_| {
            let field = parts.next().ok_or_else(malformed)?;
            let value = if field.is_empty() {
                Value::Null
            } else {
                Value::Integer(integer::input(field, Type::Int4)?)
            };
            Ok((Type::Int4, value))
        }),
        Default::default(),
    )?;
    if parts.next().is_some() {
        return Err(malformed());
    }
    Ok(record)
}

pub(super) fn binary(mut data: &[u8], width: u8) -> Result<Value> {
    let malformed = || SqlError::new("22P03", "invalid binary composite range bound");
    let mut read = || {
        let (raw, rest) = data.split_at_checked(4).ok_or_else(malformed)?;
        data = rest;
        Ok::<_, SqlError>(i32::from_be_bytes(raw.try_into().expect("four bytes")))
    };
    if read()? != i32::from(width) {
        return Err(malformed());
    }
    let value = record::build(
        (0..width).map(|_| {
            if read()? != Type::Int4.oid() {
                return Err(malformed());
            }
            let field = match read()? {
                -1 => Value::Null,
                4 => Value::Integer(read()?.into()),
                _ => return Err(malformed()),
            };
            Ok((Type::Int4, field))
        }),
        Default::default(),
    )?;
    if !data.is_empty() {
        return Err(malformed());
    }
    Ok(value)
}
