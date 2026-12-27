use super::{
    bind::{self, Bound, Kind},
    discovery,
    functions::Function,
    types::*,
};

pub(crate) const TYPE: Type = Type::Scalar(discovery::Kind::Tid);

// tidin uses strtoul in base ten and checks the delimiter at the end pointer.
fn number(text: &str) -> Option<u64> {
    if text.is_empty() {
        return Some(0);
    }
    let text = text.trim_start_matches(|c| matches!(c, ' ' | '\t'..='\r'));
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if !digits.as_bytes().first()?.is_ascii_digit() {
        return None;
    }
    let magnitude = digits.parse::<u64>().ok()?;
    Some(if negative {
        magnitude.wrapping_neg()
    } else {
        magnitude
    })
}

fn coordinates(text: &str) -> Option<(u32, u16)> {
    let first = text.find(['(', ',', ')'])?;
    if text.as_bytes()[first] == b')' {
        return None;
    }
    let (block, tail) = text[first + 1..].split_once(',')?;
    let (offset, _) = tail.split_once(')')?;
    let block = number(block)?;
    let truncated = block as u32;
    if block != u64::from(truncated) && block != truncated as i32 as u64 {
        return None;
    }
    Some((truncated, u16::try_from(number(offset)?).ok()?))
}

pub(super) fn input(text: &str) -> Result<Value> {
    coordinates(text)
        .map(|(b, o)| Value::Tid(b, o))
        .ok_or_else(|| {
            SqlError::new(
                "22P02",
                format!("invalid input syntax for type tid: \"{text}\""),
            )
        })
}

pub(crate) fn binary(block: u32, offset: u16) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(6);
    bytes.extend_from_slice(&block.to_be_bytes());
    bytes.extend_from_slice(&offset.to_be_bytes());
    bytes
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Value> {
    if bytes.len() < 6 {
        return Err(SqlError::new("08P01", "insufficient data left in message"));
    }
    if bytes.len() > 6 {
        return Err(SqlError::new(
            "22P03",
            "incorrect binary data format in bind parameter",
        ));
    }
    Ok(Value::Tid(
        u32::from_be_bytes(bytes[..4].try_into().unwrap()),
        u16::from_be_bytes(bytes[4..].try_into().unwrap()),
    ))
}

pub(super) fn argument(input: Bound, position: usize) -> Result<Bound> {
    if !matches!(input.ty, TYPE | Type::Unknown) {
        return Err(SqlError::new("42883", "expected a tid argument").at(position));
    }
    bind::coerce(input, TYPE)
}

pub(super) fn pair(function: Function, a: Bound, b: Bound, position: usize) -> Result<Bound> {
    use Function::*;
    let (operator, ty) = match function {
        TidEq => ("=", Type::Bool),
        TidNe => ("<>", Type::Bool),
        TidGt => (">", Type::Bool),
        TidLt => ("<", Type::Bool),
        TidGe => (">=", Type::Bool),
        TidLe => ("<=", Type::Bool),
        BtTidCmp => ("bttidcmp", Type::Int4),
        TidLarger => ("tidlarger", TYPE),
        TidSmaller => ("tidsmaller", TYPE),
        _ => unreachable!(),
    };
    Ok(Bound {
        kind: Kind::Binary(
            operator.into(),
            Box::new(argument(a, position)?),
            Box::new(argument(b, position)?),
        ),
        ty,
        label: super::functions::name_for_oid(function as u32)
            .unwrap()
            .into(),
    })
}
