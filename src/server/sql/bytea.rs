use super::types::*;
use std::fmt::Write;

pub fn input(text: &str) -> Result<Vec<u8>> {
    if let Some(hex) = text.strip_prefix("\\x") {
        let mut chars = hex.chars();
        let mut out = Vec::with_capacity(hex.len() / 2);
        let digit = |c: char| {
            c.to_digit(16).filter(|_| c.is_ascii()).ok_or_else(|| {
                SqlError::new("22023", format!("invalid hexadecimal digit: \"{c}\""))
            })
        };
        while let Some(c) = chars.next() {
            if matches!(c, ' ' | '\n' | '\r' | '\t') {
                continue;
            }
            let high = digit(c)?;
            let low = chars.next().ok_or_else(|| {
                SqlError::new("22023", "invalid hexadecimal data: odd number of digits")
            })?;
            out.push((high * 16 + digit(low)?) as u8);
        }
        return Ok(out);
    }
    escape(text)
}

pub(super) fn escape(text: &str) -> Result<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            out.push(bytes[i]);
            i += 1;
        } else if bytes.get(i + 1) == Some(&b'\\') {
            out.push(b'\\');
            i += 2;
        } else if i + 3 < bytes.len()
            && (b'0'..=b'3').contains(&bytes[i + 1])
            && (b'0'..=b'7').contains(&bytes[i + 2])
            && (b'0'..=b'7').contains(&bytes[i + 3])
        {
            out.push(
                (bytes[i + 1] - b'0') * 64 + (bytes[i + 2] - b'0') * 8 + (bytes[i + 3] - b'0'),
            );
            i += 4;
        } else {
            return Err(SqlError::new(
                "22P02",
                "invalid input syntax for type bytea",
            ));
        }
    }
    Ok(out)
}

pub fn output(bytes: &[u8], escape: bool) -> String {
    let mut result = String::new();
    if !escape {
        result.push_str("\\x");
    }
    for &byte in bytes {
        if !escape {
            write!(result, "{byte:02x}").expect("String write");
        } else if byte == b'\\' {
            result.push_str("\\\\");
        } else if (0x20..=0x7e).contains(&byte) {
            result.push(byte as char);
        } else {
            write!(result, "\\{byte:03o}").expect("String write");
        }
    }
    result
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if source != Type::Bytea && target != Type::Bytea {
        return Ok(());
    }
    if matches!(
        (source, target),
        (
            Type::Bytea,
            Type::Bytea | Type::Text | Type::Name | Type::Int2 | Type::Int4 | Type::Int8
        ) | (
            Type::Unknown | Type::Text | Type::Name | Type::Int2 | Type::Int4 | Type::Int8,
            Type::Bytea
        )
    ) {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!(
            "cannot cast type {} to {}",
            source.display_name(),
            target.display_name()
        ),
    ))
}

pub fn integer(bytes: &[u8], target: Type) -> Result<i64> {
    if bytes.len() > target.size() as usize {
        return Err(SqlError::new(
            "22003",
            format!("{} out of range", target.display_name()),
        ));
    }
    let value = bytes
        .iter()
        .fold(0_u64, |value, byte| (value << 8) | *byte as u64);
    match target {
        Type::Int2 => Ok(value as i16 as i64),
        Type::Int4 => Ok(value as i32 as i64),
        Type::Int8 => Ok(value as i64),
        _ => Err(SqlError::new("XX000", "invalid bytea integer cast")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_bytes_round_trip_in_both_text_encodings() {
        let bytes: Vec<u8> = (0..=255).collect();
        for escape in [false, true] {
            assert_eq!(input(&output(&bytes, escape)).unwrap(), bytes);
        }
        assert_eq!(input("\\x 00 ff\n7F").unwrap(), [0, 255, 127]);
        assert_eq!(input("\\x0 0").unwrap_err().code, "22023");
        assert_eq!(input("\\400").unwrap_err().code, "22P02");
        assert_eq!(input("\\x0").unwrap_err().code, "22023");
    }

    #[test]
    fn byte_payloads_obey_parameter_and_snapshot_budgets() {
        use crate::sql::{Catalog, parser, run};
        let data = Value::Bytes(vec![0; 1024 * 1024 + 1]);
        assert_eq!(
            crate::sql::parameters::validate(&[Type::Bytea], &[data])
                .unwrap_err()
                .code,
            "54000"
        );
        let mut catalog = Catalog::default();
        run("CREATE TABLE bytea_budget (data bytea)", &mut catalog).unwrap();
        run("INSERT INTO bytea_budget VALUES ('\\x00ff')", &mut catalog).unwrap();
        let parser::Statement::Select(query) =
            parser::parse("SELECT data FROM bytea_budget").unwrap()
        else {
            panic!("SELECT expected")
        };
        let snapshot = catalog.snapshot_for_select(&query, 1 << 20).unwrap();
        assert_eq!(
            catalog
                .snapshot_for_select(&query, snapshot.payload_bytes() - 1)
                .err()
                .unwrap()
                .code,
            "54000"
        );
        assert_eq!(
            snapshot.payload_bytes(),
            catalog
                .snapshot_for_select(&query, snapshot.payload_bytes())
                .unwrap()
                .payload_bytes()
        );
        run("DROP TABLE bytea_budget", &mut catalog).unwrap();
        run("CREATE TABLE bytea_budget (data bytea)", &mut catalog).unwrap();
        run(
            &format!(
                "INSERT INTO bytea_budget VALUES ('\\x{}')",
                "00".repeat(1024)
            ),
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            catalog
                .snapshot_for_select(&query, snapshot.payload_bytes())
                .err()
                .unwrap()
                .code,
            "54000"
        );
    }
}
