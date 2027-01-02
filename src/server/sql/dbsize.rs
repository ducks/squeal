use super::bind::{Bound, Kind, coerce_with_context};
use super::functions::Function;
use super::numeric::{self, Numeric};
use super::types::*;

const UNITS: [&str; 6] = ["bytes", "kB", "MB", "GB", "TB", "PB"];

pub(super) fn bind(
    function: Function,
    name: &str,
    mut inputs: Vec<Bound>,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let invalid = |args: &[Bound]| {
        let types = args
            .iter()
            .map(|a| a.ty.display_name())
            .collect::<Vec<_>>()
            .join(", ");
        SqlError::new("42883", format!("function {name}({types}) does not exist"))
            .hint("No function matches the given name and argument types. You might need to add explicit type casts.")
            .at(position)
    };
    let fork = if function == Function::RelationSize && inputs.len() == 2 {
        if !matches!(
            inputs[0].ty.domain_base().string_cast_type(),
            Type::Oid | Type::Regclass | Type::Unknown
        ) || !matches!(
            inputs[1].ty.domain_base().string_cast_type(),
            Type::Text | Type::Unknown | Type::Name
        ) {
            return Err(invalid(&inputs));
        }
        Some(coerce_with_context(
            inputs.pop().unwrap(),
            Type::Text,
            context,
        )?)
    } else {
        None
    };
    let [input] = inputs
        .try_into()
        .map_err(|args: Vec<Bound>| invalid(&args))?;
    let (input, ty) = match (function, input.ty.domain_base().string_cast_type()) {
        (Function::RelationSize, Type::Oid | Type::Regclass | Type::Unknown) => (
            coerce_with_context(input, Type::Regclass, context)?,
            Type::Int8,
        ),
        (Function::SizePretty, Type::Int8 | Type::Numeric) => (input, Type::Text),
        (Function::SizePretty, Type::Unknown | Type::Int2 | Type::Int4) => {
            let message = format!("function {name}({}) is not unique", input.ty.display_name());
            return Err(SqlError::new("42725", message)
                .hint("Could not choose a best candidate function. You might need to add explicit type casts.")
                .at(position));
        }
        (
            Function::SizeBytes,
            Type::Text | Type::Unknown | Type::Name | Type::Scalar(super::discovery::Kind::Bpchar),
        ) => (coerce_with_context(input, Type::Text, context)?, Type::Int8),
        _ => return Err(invalid(&[input])),
    };
    let mut args = vec![input];
    args.extend(fork);
    Ok(Bound {
        kind: Kind::Size(function, args),
        ty,
        label: name.into(),
    })
}

pub(super) fn evaluate(
    function: Function,
    value: Value,
    fork: Option<Value>,
    context: EvaluationContext,
) -> Result<Value> {
    if value == Value::Null || fork == Some(Value::Null) {
        return Ok(Value::Null);
    }
    if function == Function::ColumnCompression {
        let input = match value {
            Value::Text(ref text) => text.as_bytes(),
            Value::Bytes(ref bytes) => bytes.as_slice(),
            _ => return Ok(Value::Null),
        };
        return Ok(
            if fork == Some(Value::Bool(true))
                && input.len() > 2000
                && super::pglz::compressed_size(input).is_some()
            {
                Value::Text("pglz".into())
            } else {
                Value::Null
            },
        );
    }
    if let Some(Value::Text(name)) = fork {
        match name.as_str() {
            "main" => (),
            "fsm" | "vm" | "init" => {
                return Err(SqlError::new(
                    "0A000",
                    "only the main relation fork is supported",
                ));
            }
            _ => {
                return Err(SqlError::new("22023", "invalid fork name")
                    .hint("Valid fork names are \"main\", \"fsm\", \"vm\", and \"init\"."));
            }
        }
    }
    match (function, value) {
        (Function::RelationSize, Value::Relation(oid)) => {
            let relations = context.relations.ok_or_else(|| {
                SqlError::new("0A000", "relation sizes require a catalog snapshot")
            })?;
            if let Some(&bytes) = relations.sizes.get(&oid) {
                return Ok(Value::Integer(bytes as i64));
            }
            if super::regclass::catalog_name(oid).is_some()
                || relations.names.values().any(|&value| value == oid)
            {
                return Err(SqlError::new("0A000", "unsupported relation size"));
            }
            Ok(Value::Null)
        }
        (Function::SizePretty, Value::Integer(n)) => pretty(numeric::input(&n.to_string())?),
        (Function::SizePretty, Value::Numeric(n)) => pretty(n),
        (Function::SizeBytes, Value::Text(text)) => bytes(&text).map(Value::Integer),
        _ => Err(SqlError::new("XX000", "invalid size function argument")),
    }
}

fn pretty(size: Numeric) -> Result<Value> {
    let limit = numeric::input("10240")?;
    if size.clone().abs() < limit {
        return Ok(Value::Text(format!("{} bytes", size.output())));
    }
    // Round from the original byte count each time to avoid double rounding.
    for (i, unit) in UNITS.iter().enumerate().skip(1) {
        let rounded = size.divide_rounded(1i64 << (10 * i))?;
        if i + 1 == UNITS.len() || rounded.clone().abs() < limit {
            return Ok(Value::Text(format!("{} {unit}", rounded.output())));
        }
    }
    unreachable!()
}

fn bytes(original: &str) -> Result<i64> {
    let invalid = || SqlError::new("22023", format!("invalid size: \"{original}\""));
    let space = |c: char| matches!(c, ' ' | '\t'..='\r');
    let text = original.trim_matches(space);
    let (number, unit) = text.split_at(numeric::prefix_len(text).ok_or_else(invalid)?);
    let size = numeric::input(number)?;
    let unit = unit.trim_start_matches(space);
    if unit.is_empty() || unit.eq_ignore_ascii_case("B") || unit.eq_ignore_ascii_case("bytes") {
        return size.integer(Type::Int8);
    }
    let index = UNITS
        .iter()
        .position(|candidate| unit.eq_ignore_ascii_case(candidate))
        .ok_or_else(|| {
            invalid()
                .detail(format!("Invalid size unit: \"{unit}\"."))
                .hint(r#"Valid units are "bytes", "B", "kB", "MB", "GB", "TB", and "PB"."#)
        })?;
    let multiplier = numeric::input(&(1i64 << (10 * index)).to_string())?;
    size.multiply(&multiplier)?.integer(Type::Int8)
}
