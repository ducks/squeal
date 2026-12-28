use super::*;

pub(super) fn junk(chars: &[char], start: usize, i: usize, kind: &str) -> SqlError {
    let end = i + chars[i..]
        .iter()
        .take_while(|c| c.is_alphanumeric() || **c == '_' || **c == '$')
        .count();
    let token = chars[start..end].iter().collect::<String>();
    SqlError::new(
        "42601",
        format!("trailing junk after {kind} at or near \"{token}\""),
    )
    .at(start + 1)
}

// Convert without narrowing to int8. The parser chooses int4, int8 or numeric
// after folding a leading minus sign into the magnitude.
pub(super) fn radix(chars: &[char], cursor: &mut usize) -> Result<String> {
    let start = *cursor;
    let (base, kind) = match chars[start + 1] {
        'x' | 'X' => (16, "hexadecimal"),
        'o' | 'O' => (8, "octal"),
        _ => (2, "binary"),
    };
    *cursor += 2;
    let mut digits = vec![0u32];
    while let Some(&c) = chars.get(*cursor) {
        if c == '_' && chars.get(*cursor + 1).is_some_and(|c| c.is_digit(base)) {
            *cursor += 1;
            continue;
        }
        let Some(mut carry) = c.to_digit(base) else {
            break;
        };
        if *cursor - start >= 4096 + 2 {
            return Err(
                SqlError::new("54000", "integer literal exceeds digit limit").at(start + 1),
            );
        }
        for digit in &mut digits {
            let n = *digit * base + carry;
            *digit = n % 10;
            carry = n / 10;
        }
        while carry > 0 {
            digits.push(carry % 10);
            carry /= 10;
        }
        *cursor += 1;
    }
    if *cursor == start + 2 {
        let prefix = chars[start..*cursor].iter().collect::<String>();
        return Err(SqlError::new(
            "42601",
            format!("invalid {kind} integer at or near \"{prefix}\""),
        )
        .at(start + 1));
    }
    if chars
        .get(*cursor)
        .is_some_and(|c| c.is_alphanumeric() || *c == '_')
    {
        return Err(junk(chars, start, *cursor, "numeric literal"));
    }
    Ok(digits
        .into_iter()
        .rev()
        .map(|d| char::from(b'0' + d as u8))
        .collect())
}
