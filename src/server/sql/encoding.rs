use super::{
    bind::{Bound, Kind, coerce_with_context},
    functions::Function,
    types::*,
};

pub(super) fn bind(
    function: Function,
    a: Bound,
    b: Bound,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let text = |ty: Type| {
        matches!(
            ty.domain_base().string_cast_type(),
            Type::Unknown | Type::Text | Type::Name | Type::Scalar(super::discovery::Kind::Bpchar)
        )
    };
    let (left, right, ty) = match function {
        Function::ConvertFrom if matches!(a.ty, Type::Bytea | Type::Unknown) && text(b.ty) => {
            (Type::Bytea, Type::Name, Type::Text)
        }
        Function::Position
            if (text(a.ty) || a.ty == Type::Char) && (text(b.ty) || b.ty == Type::Char) =>
        {
            (Type::Text, Type::Text, Type::Int4)
        }
        Function::Position
            if matches!(a.ty, Type::Bit(_) | Type::Varbit(_) | Type::Bytea)
                || matches!(b.ty, Type::Bit(_) | Type::Varbit(_) | Type::Bytea) =>
        {
            return Err(SqlError::new("0A000", "only text POSITION is supported").at(position));
        }
        _ => {
            return Err(
                SqlError::new("42883", "function does not exist for these types").at(position),
            );
        }
    };
    Ok(Bound {
        kind: Kind::Encoding(
            function,
            Box::new(coerce_with_context(a, left, context)?),
            Box::new(coerce_with_context(b, right, context)?),
        ),
        ty,
        label: super::functions::name_for_oid(function as u32)
            .unwrap()
            .into(),
    })
}

pub(super) fn evaluate(function: Function, a: Value, b: Value) -> Result<Value> {
    match (function, a, b) {
        (_, Value::Null, _) | (_, _, Value::Null) => Ok(Value::Null),
        (Function::Position, Value::Text(haystack), Value::Text(needle)) => {
            Ok(Value::Integer(haystack.find(&needle).map_or(0, |index| {
                haystack[..index].chars().count() as i64 + 1
            })))
        }
        (Function::ConvertFrom, Value::Bytes(bytes), Value::Text(name)) => {
            convert(bytes, &name).map(Value::Text)
        }
        _ => Err(SqlError::new(
            "XX000",
            "invalid encoding function arguments",
        )),
    }
}

fn convert(bytes: Vec<u8>, name: &str) -> Result<String> {
    let normalized: String = name
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|b| b.to_ascii_lowercase() as char)
        .collect();
    match normalized.as_str() {
        "utf8" | "unicode" => {
            let invalid = || SqlError::new("22021", "invalid byte sequence for encoding \"UTF8\"");
            if bytes.contains(&0) {
                return Err(invalid());
            }
            String::from_utf8(bytes).map_err(|_| invalid())
        }
        "euckr" => euc_kr(&bytes),
        _ => Err(SqlError::new(
            "0A000",
            "only UTF8 and EUC_KR conversion is supported",
        )),
    }
}

fn euc_kr(bytes: &[u8]) -> Result<String> {
    // The WHATWG decoder also accepts UHC extensions. Validate both bytes
    // against PostgreSQL's narrower EUC range before doing any conversion.
    let mut input = bytes;
    while let Some((&lead, rest)) = input.split_first() {
        input = match (lead, rest) {
            (1..=127, _) => rest,
            (0xa1..=0xfe, [0xa1..=0xfe, tail @ ..]) => tail,
            _ => {
                return Err(SqlError::new(
                    "22021",
                    "invalid byte sequence for encoding \"EUC_KR\"",
                ));
            }
        };
    }
    // PostgreSQL's EUC_KR table includes the Korean postal symbol added
    // at A2E8, absent from the WHATWG index. Split only at character boundaries.
    let mut text = String::with_capacity(bytes.len());
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii() {
            i += 1;
        } else {
            if bytes[i..].starts_with(&[0xa2, 0xe8]) {
                decode_chunk(&bytes[start..i], &mut text)?;
                text.push('\u{327e}');
                start = i + 2;
            }
            i += 2;
        }
    }
    decode_chunk(&bytes[start..], &mut text)?;
    Ok(text)
}

fn decode_chunk(bytes: &[u8], text: &mut String) -> Result<()> {
    let decoded = encoding_rs::EUC_KR
        .decode_without_bom_handling_and_without_replacement(bytes)
        .ok_or_else(|| SqlError::new("22P05", "character has no equivalent in UTF8"))?;
    text.push_str(&decoded);
    Ok(())
}
