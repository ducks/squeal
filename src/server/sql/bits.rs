use super::types::*;

pub(super) const MAX: u32 = 1024 * 1024;

pub(super) fn valid(value: &str, ty: Type) -> bool {
    value.len() <= MAX as usize
        && value.bytes().all(|b| matches!(b, b'0' | b'1'))
        && match ty {
            Type::Bit(Some(n)) => value.len() == n as usize,
            Type::Varbit(Some(n)) => value.len() <= n as usize,
            Type::Bit(None) | Type::Varbit(None) => true,
            _ => false,
        }
}

fn resize(mut value: String, ty: Type, explicit: bool) -> Result<Value> {
    let n = ty.typmod();
    if n > 0 {
        let n = n as usize;
        if n > MAX as usize {
            return Err(SqlError::new("54000", "bit string too long"));
        }
        if explicit {
            value.truncate(n);
            if matches!(ty, Type::Bit(_)) && value.len() < n {
                value.extend(std::iter::repeat_n('0', n - value.len()));
            }
        } else if matches!(ty, Type::Bit(_)) && value.len() != n {
            return Err(SqlError::new(
                "22026",
                format!(
                    "bit string length {} does not match type bit({n})",
                    value.len()
                ),
            ));
        } else if value.len() > n {
            return Err(SqlError::new(
                "22001",
                format!("bit string too long for type bit varying({n})"),
            ));
        }
    }
    Ok(Value::Bits(value))
}

pub(super) fn input(text: &str, ty: Type, explicit: bool) -> Result<Value> {
    let (digits, width) = match text.as_bytes().first() {
        Some(b'x' | b'X') => (&text[1..], 4),
        Some(b'b' | b'B') => (&text[1..], 1),
        _ => (text, 1),
    };
    if digits.len() > MAX as usize / width {
        return Err(SqlError::new("54000", "bit string too long"));
    }
    let mut out = String::with_capacity(digits.len() * width);
    for c in digits.chars() {
        let digit = c.to_digit(1 << width).ok_or_else(|| {
            let kind = if width == 4 { "hexadecimal" } else { "binary" };
            SqlError::new("22P02", format!("\"{c}\" is not a valid {kind} digit"))
        })?;
        for i in (0..width).rev() {
            out.push(if digit & (1 << i) == 0 { '0' } else { '1' });
        }
    }
    resize(out, ty, explicit)
}

pub(super) fn validate_cast(source: Type, target: Type) -> Result<()> {
    use Type::*;
    if !(source.is_bits() || target.is_bits())
        || (source.is_bits() && target.is_bits())
        || matches!(
            (source.string_cast_type(), target.string_cast_type()),
            (Text | Name | Unknown, Bit(_) | Varbit(_))
                | (Bit(_) | Varbit(_), Text | Name)
                | (Int4 | Int8, Bit(_))
                | (Bit(_), Int4 | Int8)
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

pub(super) fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    validate_cast(source, target)?;
    match value {
        Value::Null => Ok(Value::Null),
        Value::Text(s) => input(&s, target, explicit),
        Value::Integer(v) => {
            let width = target.typmod().max(1) as usize;
            if width > MAX as usize {
                return Err(SqlError::new("54000", "bit string too long"));
            }
            Ok(Value::Bits(
                (0..width)
                    .rev()
                    .map(|i| if (v >> i.min(63)) & 1 == 0 { '0' } else { '1' })
                    .collect(),
            ))
        }
        Value::Bits(s) if target.is_bits() => resize(s, target, explicit),
        Value::Bits(s) if matches!(target, Type::Int4 | Type::Int8) => {
            let width = target.size() as usize * 8;
            if s.len() > width {
                return Err(SqlError::new("22003", "integer out of range"));
            }
            let n = s.bytes().fold(0i64, |n, b| (n << 1) | i64::from(b - b'0'));
            Ok(Value::Integer(if width == 32 {
                n as i32 as i64
            } else {
                n
            }))
        }
        Value::Bits(s) => cast_context(Value::Text(s), Type::Text, target, explicit, context),
        _ => Err(SqlError::new("XX000", "invalid bit conversion")),
    }
}

pub(crate) fn decode(data: &[u8]) -> Result<Value> {
    let short = || SqlError::new("08P01", "insufficient data left in message");
    let count = i32::from_be_bytes(data.get(..4).ok_or_else(short)?.try_into().unwrap());
    if count < 0 {
        return Err(SqlError::new(
            "22P03",
            "invalid length in external bit string",
        ));
    }
    if count > MAX as i32 {
        return Err(SqlError::new("54000", "bit string too long"));
    }
    let n = count as usize;
    match data.len().cmp(&(4 + n.div_ceil(8))) {
        std::cmp::Ordering::Less => return Err(short()),
        std::cmp::Ordering::Greater => {
            return Err(SqlError::new("22P03", "invalid binary bit string"));
        }
        _ => {}
    }
    Ok(Value::Bits(
        (0..n)
            .map(|i| {
                if data[4 + i / 8] & (128 >> (i % 8)) == 0 {
                    '0'
                } else {
                    '1'
                }
            })
            .collect(),
    ))
}

pub(crate) fn encode(value: &str) -> Vec<u8> {
    let mut out = vec![0; 4 + value.len().div_ceil(8)];
    out[..4].copy_from_slice(&(value.len() as i32).to_be_bytes());
    for (i, b) in value.bytes().enumerate() {
        if b == b'1' {
            out[4 + i / 8] |= 128 >> (i % 8);
        }
    }
    out
}
