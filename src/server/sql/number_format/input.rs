use super::*;

fn parse_roman(input: &str) -> Result<Value> {
    let invalid = || SqlError::new("22P02", "invalid Roman numeral");
    if input.is_empty() {
        return Err(SqlError::new(
            "22P02",
            "invalid input syntax for type numeric: \" \"",
        ));
    }
    let word = input.split_ascii_whitespace().next().ok_or_else(invalid)?;
    if word.len() > 15 {
        return Err(invalid());
    }
    let word = word.to_ascii_uppercase();
    let mut previous = 0;
    let mut total = 0;
    for ch in word.bytes().rev() {
        let n = match ch {
            b'I' => 1,
            b'V' => 5,
            b'X' => 10,
            b'L' => 50,
            b'C' => 100,
            b'D' => 500,
            b'M' => 1000,
            _ => return Err(invalid()),
        };
        total += if n < previous { -n } else { n };
        previous = n;
    }
    if roman(total, true, false) != word {
        return Err(invalid());
    }
    numeric::input(&total.to_string()).map(Value::Numeric)
}

pub(in crate::sql) fn parse(input: &str, mask: &str) -> Result<Value> {
    if mask.is_empty() {
        return Ok(Value::Null);
    }
    if mask.len() > 4096 {
        return Err(unsupported());
    }
    let upper = mask.to_ascii_uppercase();
    if upper.contains("RN") {
        if upper.matches("RN").count() > 1 {
            return Err(SqlError::new("42601", "cannot use \"RN\" twice"));
        }
        if !matches!(upper.trim(), "RN" | "FMRN") {
            return Err(
                SqlError::new("42601", "\"RN\" is incompatible with other formats")
                    .detail("\"RN\" may only be used together with \"FM\"."),
            );
        }
        return parse_roman(input);
    }
    if upper.contains("EEEE") {
        return Err(unsupported());
    }
    let (items, _) = tokens(mask)?;
    let point = items
        .iter()
        .position(|t| *t == Decimal)
        .unwrap_or(items.len());
    let has_point = point < items.len();
    let width = count(&items[..point]);
    let post = count(&items[point..]);
    if width == 0 || width + post > 1000 {
        return Err(unsupported());
    }
    let scale = if let Some(index) = items.iter().position(|t| *t == Scale) {
        if point < items.len() || items[index + 1..].contains(&Scale) {
            return Err(unsupported());
        }
        count(&items[index + 1..])
    } else {
        0
    };
    let mut chars = input.chars().peekable();
    let mut sign = None;
    let mut digits = String::new();
    let mut decimal = false;
    let mut fraction = 0;
    let bracket = items.contains(&Brackets);
    let suffix = items.iter().any(|t| matches!(t, Sign | Minus | Both));
    for t in items {
        match t {
            Digit(_) | Decimal => {
                chars.next_if_eq(&' ');
                if sign.is_none() && matches!(t, Digit(_)) && (digits.is_empty() || digits == ".") {
                    sign = chars.next_if(|c| matches!(c, '+' | '-') || bracket && *c == '<');
                }
                if decimal && fraction == post {
                    continue;
                }
                if let Some(c) = chars.next_if(char::is_ascii_digit) {
                    digits.push(c);
                    fraction += usize::from(decimal);
                } else if has_point && !decimal && chars.next_if_eq(&'.').is_some() {
                    digits.push('.');
                    decimal = true;
                }
                if suffix && sign.is_none() && !digits.is_empty() && digits != "." {
                    sign = chars.next_if(|c| matches!(c, '+' | '-'));
                }
            }
            Group => {
                chars.next_if_eq(&',');
            }
            Literal(_) => {
                chars.next_if(|c| !c.is_ascii_digit() && !matches!(c, '.' | ',' | '+' | '-' | '<'));
            }
            Minus | Plus | Both | Sign if sign.is_none() => {
                sign = chars.next_if(|c| matches!(c, '+' | '-'));
            }
            _ => {}
        }
    }
    if let Some(c) = sign {
        digits.insert(0, if c == '<' { '-' } else { c })
    }
    if digits.is_empty() {
        return Err(SqlError::new(
            "22P02",
            "invalid input syntax for type numeric: \" \"",
        ));
    }
    let mut n = numeric::input(&digits)?.apply(numeric::modifier(
        (width + fraction) as i32,
        fraction as i32,
    )?)?;
    if scale > 0 {
        let mut factor = numeric::input(&format!("1e-{scale}"))?;
        factor.round_scale(16 + scale as i16);
        n = n.multiply(&factor)?;
    }
    Ok(Value::Numeric(n))
}
