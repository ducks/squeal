use super::types::*;

pub fn input(value: &str) -> u8 {
    let bytes = value.as_bytes();
    if bytes.len() == 4 && bytes[0] == b'\\' && bytes[1..].iter().all(|b| (b'0'..=b'7').contains(b))
    {
        let octal = ((bytes[1] - b'0') as u16) * 64
            + ((bytes[2] - b'0') as u16) * 8
            + (bytes[3] - b'0') as u16;
        octal as u8
    } else {
        bytes.first().copied().unwrap_or(0)
    }
}

pub fn output(value: u8) -> String {
    match value {
        0 => String::new(),
        1..=127 => (value as char).to_string(),
        _ => format!("\\{value:03o}"),
    }
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    if source != Type::Char && target != Type::Char {
        return Ok(());
    }
    if source == target
        || matches!(
            (source, target),
            (
                Type::Unknown | Type::Text | Type::Name | Type::Int4,
                Type::Char
            ) | (Type::Char, Type::Text | Type::Name | Type::Int4)
        )
    {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn every_byte_round_trips_and_zero_is_not_null() {
        for byte in 0..=255 {
            assert_eq!(input(&output(byte)), byte);
            assert_eq!(
                cast(Value::Byte(byte), Type::Char, Type::Int4).unwrap(),
                Value::Integer(byte as i8 as i64)
            );
        }
        assert_eq!(Value::Byte(0).wire(), Some(String::new()));
        assert_eq!(Value::Null.wire(), None);
        for integer in [-129, 128] {
            assert_eq!(
                cast(Value::Integer(integer), Type::Int4, Type::Char)
                    .unwrap_err()
                    .code,
                "22003"
            );
        }
    }

    #[test]
    fn internal_char_requires_quoted_sql_type_and_valid_storage() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE fixed (value char)", &mut catalog).unwrap();
        assert_eq!(
            run("SELECT value FROM fixed", &mut catalog)
                .unwrap()
                .columns[0]
                .ty,
            Type::Character(1)
        );
        run("CREATE TABLE bytes (value \"char\")", &mut catalog).unwrap();
        run("INSERT INTO bytes VALUES ('')", &mut catalog).unwrap();
        catalog.validate().unwrap();
        let mut data = serde_json::to_value(&catalog).unwrap();
        data["tables"]["bytes"]["rows"][0][0]["Byte"] = 256.into();
        assert!(serde_json::from_value::<Catalog>(data).is_err());
        let mut data = serde_json::to_value(&catalog).unwrap();
        data["tables"]["bytes"]["rows"][0][0] = serde_json::json!({"Integer": 0});
        assert!(
            serde_json::from_value::<Catalog>(data)
                .unwrap()
                .validate()
                .is_err()
        );
    }
}
