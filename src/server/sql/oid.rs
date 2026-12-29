use super::types::*;

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    if (source == Type::Oid || target == Type::Oid)
        && (source == Type::Bool || target == Type::Bool)
    {
        return Err(SqlError::new(
            "42846",
            format!(
                "cannot cast type {} to {}",
                source.display_name(),
                target.display_name()
            ),
        ));
    }
    Ok(())
}

pub fn parse(input: &str) -> Result<u32> {
    parse_number(input, false).map(|(value, _)| value)
}

pub(super) fn parse_number(input: &str, vector: bool) -> Result<(u32, &str)> {
    let (value, tail) = parse_unsigned(input, vector, "oid", false)?;
    Ok((value as u32, tail))
}

pub(super) fn parse_unsigned<'a>(
    input: &'a str,
    vector: bool,
    name: &str,
    wide: bool,
) -> Result<(u64, &'a str)> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type {name}: \"{input}\""),
        )
    };
    let range = || {
        SqlError::new(
            "22003",
            format!("value \"{input}\" is out of range for type {name}"),
        )
    };
    let whitespace = |c: char| matches!(c, ' ' | '\t'..='\r');
    let mut text = input.trim_start_matches(whitespace);
    let negative = text.starts_with('-');
    if negative || text.starts_with('+') {
        text = &text[1..];
    }
    let radix = if (text.starts_with("0x") || text.starts_with("0X"))
        && text.as_bytes().get(2).is_some_and(u8::is_ascii_hexdigit)
    {
        text = &text[2..];
        16
    } else if (text.starts_with("0b") || text.starts_with("0B"))
        && matches!(text.as_bytes().get(2), Some(b'0' | b'1'))
    {
        text = &text[2..];
        2
    } else if text.starts_with('0') {
        8
    } else {
        10
    };
    let mut number = Some(0_u64);
    let mut end = 0;
    for (index, c) in text.char_indices() {
        let Some(digit) = c.to_digit(radix) else {
            break;
        };
        number = number.and_then(|n| n.checked_mul(radix as u64)?.checked_add(digit as u64));
        end = index + c.len_utf8();
    }
    if end == 0 {
        return Err(invalid());
    }
    let number = number.ok_or_else(range)?;
    if !vector && !text[end..].chars().all(whitespace) {
        return Err(invalid());
    }
    // uint32in_subr accepts signed spellings whose strtoul result agrees after
    // either unsigned or signed extension of the low 32 bits.
    let unsigned = if negative {
        number.wrapping_neg()
    } else {
        number
    };
    let oid = unsigned as u32;
    if !wide && unsigned != oid as u64 && unsigned != oid as i32 as i64 as u64 {
        return Err(range());
    }
    Ok((if wide { unsigned } else { u64::from(oid) }, &text[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn stored_and_bound_oids_require_unsigned_values() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE objects (id oid)", &mut catalog).unwrap();
        run("INSERT INTO objects VALUES (4294967295)", &mut catalog).unwrap();
        catalog.validate().unwrap();
        for value in [-1, 4294967296] {
            assert_eq!(
                crate::sql::parameters::validate(&[Type::Oid], &[Value::Integer(value)])
                    .unwrap_err()
                    .code,
                "22003"
            );
            let mut json = serde_json::to_value(&catalog).unwrap();
            json["tables"]["objects"]["rows"][0][0]["Integer"] = value.into();
            let invalid: Catalog = serde_json::from_value(json).unwrap();
            assert!(invalid.validate().is_err());
        }
    }

    #[test]
    fn oid_casts_keep_int4_reinterpretation_separate_from_int8_checks() {
        assert_eq!(
            cast(Value::Integer(-1), Type::Int4, Type::Oid).unwrap(),
            Value::Integer(4294967295)
        );
        assert_eq!(
            cast(Value::Integer(-1), Type::Int8, Type::Oid)
                .unwrap_err()
                .code,
            "22003"
        );
        assert_eq!(
            cast(Value::Integer(4294967295), Type::Oid, Type::Int4).unwrap(),
            Value::Integer(-1)
        );
        for (source, target) in [(Type::Bool, Type::Oid), (Type::Oid, Type::Bool)] {
            assert_eq!(cast(Value::Null, source, target).unwrap_err().code, "42846");
        }
    }
}
