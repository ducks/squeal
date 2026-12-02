use super::types::*;

pub fn input(value: &str, ty: Type) -> Result<i64> {
    let (name, magnitude_limit) = match ty {
        Type::Int4 => ("integer", 1_u64 << 31),
        Type::Int8 => ("bigint", 1_u64 << 63),
        _ => return Err(SqlError::new("XX000", "invalid integer input type")),
    };
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type {name}: \"{value}\""),
        )
    };
    let range = || {
        SqlError::new(
            "22003",
            format!("value \"{value}\" is out of range for type {name}"),
        )
    };
    let bytes = value.as_bytes();
    let mut pos = 0;
    while bytes.get(pos).is_some_and(|b| whitespace(*b)) {
        pos += 1;
    }
    let negative = bytes.get(pos) == Some(&b'-');
    if negative || bytes.get(pos) == Some(&b'+') {
        pos += 1;
    }
    let radix = if bytes.get(pos) == Some(&b'0') {
        match bytes.get(pos + 1) {
            Some(b'x' | b'X') => 16,
            Some(b'o' | b'O') => 8,
            Some(b'b' | b'B') => 2,
            _ => 10,
        }
    } else {
        10
    };
    if radix != 10 {
        pos += 2;
    }
    let first = pos;
    let mut magnitude = 0_u64;
    loop {
        match bytes.get(pos).copied() {
            Some(byte) if digit(byte, radix).is_some() => {
                // PostgreSQL checks before multiplication, but checks the final
                // signed bound only after validating trailing syntax.
                if magnitude > magnitude_limit / radix as u64 {
                    return Err(range());
                }
                magnitude = magnitude * radix as u64 + digit(byte, radix).unwrap() as u64;
                pos += 1;
            }
            Some(b'_') => {
                if radix == 10 && pos == first {
                    return Err(invalid());
                }
                pos += 1;
                if bytes.get(pos).and_then(|b| digit(*b, radix)).is_none() {
                    return Err(invalid());
                }
            }
            _ => break,
        }
    }
    if pos == first {
        return Err(invalid());
    }
    while bytes.get(pos).is_some_and(|b| whitespace(*b)) {
        pos += 1;
    }
    if pos != bytes.len() {
        return Err(invalid());
    }
    if magnitude > magnitude_limit || (!negative && magnitude == magnitude_limit) {
        return Err(range());
    }
    Ok(if negative {
        (magnitude as i64).wrapping_neg()
    } else {
        magnitude as i64
    })
}

fn whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

fn digit(byte: u8, radix: u32) -> Option<u32> {
    let value = match byte {
        b'0'..=b'9' => (byte - b'0') as u32,
        b'a'..=b'f' => (byte - b'a' + 10) as u32,
        b'A'..=b'F' => (byte - b'A' + 10) as u32,
        _ => return None,
    };
    (value < radix).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radix_separators_and_ascii_space_follow_integer_input_rules() {
        for (spelling, expected) in [
            ("0x_7f", 127),
            ("-0X80", -128),
            ("0o_17", 15),
            ("0b_10", 2),
            ("1_000", 1000),
            ("01", 1),
            (" +42\u{b}\t\r\n", 42),
            ("-0", 0),
        ] {
            for ty in [Type::Int4, Type::Int8] {
                assert_eq!(input(spelling, ty).unwrap(), expected, "{spelling}");
            }
        }
        for spelling in [
            "", " ", "+", "_1", "1_", "1__2", "0x", "0x_", "0x__1", "0o8", "0b2", "1 2", "\u{a0}1",
            "1\u{a0}",
        ] {
            assert_eq!(
                input(spelling, Type::Int4).unwrap_err().code,
                "22P02",
                "{spelling}"
            );
        }
    }

    #[test]
    fn signed_bounds_and_error_precedence_match_postgresql() {
        for (ty, min, max) in [
            (Type::Int4, i32::MIN as i64, i32::MAX as i64),
            (Type::Int8, i64::MIN, i64::MAX),
        ] {
            assert_eq!(input(&min.to_string(), ty).unwrap(), min);
            assert_eq!(input(&max.to_string(), ty).unwrap(), max);
            assert_eq!(
                input(&(max as i128 + 1).to_string(), ty).unwrap_err().code,
                "22003"
            );
            assert_eq!(
                input(&(min as i128 - 1).to_string(), ty).unwrap_err().code,
                "22003"
            );
            assert_eq!(
                input(&format!("{}x", max as i128 + 1), ty)
                    .unwrap_err()
                    .code,
                "22P02"
            );
            assert_eq!(
                input(&format!("{}0x", max as i128 + 1), ty)
                    .unwrap_err()
                    .code,
                "22003"
            );
        }
        assert_eq!(input("-0x8000000000000000", Type::Int8).unwrap(), i64::MIN);
        assert_eq!(
            input("0x8000000000000000", Type::Int8).unwrap_err().code,
            "22003"
        );
    }
}
