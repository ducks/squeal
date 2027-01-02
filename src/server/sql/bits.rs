use super::{
    bind::{Bound, Kind, coerce_with_context},
    types::*,
};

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Not,
    And,
    Or,
    Xor,
    Left,
    Right,
    Concat,
    Length,
    Count,
    Position,
    Get,
    Set,
    Substring,
    Overlay,
}

pub(super) fn bind(
    name: &str,
    args: Vec<Bound>,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    const BIT: Type = Type::Bit(None);
    const INT: Type = Type::Int4;
    let invalid = || {
        SqlError::new(
            "42883",
            format!("unsupported bit string signature for {name}"),
        )
        .at(position)
    };
    let (op, types, ty): (Op, &[Type], Type) = match (name, args.len()) {
        ("~", 1) => (Op::Not, &[BIT], BIT),
        ("&", 2) => (Op::And, &[BIT, BIT], BIT),
        ("|", 2) => (Op::Or, &[BIT, BIT], BIT),
        ("#", 2) => (Op::Xor, &[BIT, BIT], BIT),
        ("<<", 2) => (Op::Left, &[BIT, INT], BIT),
        (">>", 2) => (Op::Right, &[BIT, INT], BIT),
        ("||", 2) => (Op::Concat, &[BIT, BIT], Type::Varbit(None)),
        ("length" | "bit_length", 1) => (Op::Length, &[BIT], INT),
        ("bit_count", 1) => (Op::Count, &[BIT], Type::Int8),
        ("position", 2) => (Op::Position, &[BIT, BIT], INT),
        ("get_bit", 2) => (Op::Get, &[BIT, INT], INT),
        ("set_bit", 3) => (Op::Set, &[BIT, INT, INT], BIT),
        ("substring", 2) => (Op::Substring, &[BIT, INT], BIT),
        ("substring", 3) => (Op::Substring, &[BIT, INT, INT], BIT),
        ("overlay", 3) => (Op::Overlay, &[BIT, BIT, INT], BIT),
        ("overlay", 4) => (Op::Overlay, &[BIT, BIT, INT, INT], BIT),
        _ => return Err(invalid()),
    };
    if !args.iter().any(|a| a.ty.is_bits()) {
        return Err(invalid());
    }
    let mut bound = Vec::new();
    for (a, &ty) in args.into_iter().zip(types) {
        if ty == BIT && a.ty.is_bits() {
            bound.push(a)
        } else if a.ty == Type::Unknown || (ty == INT && matches!(a.ty, Type::Int2 | Type::Int4)) {
            bound.push(coerce_with_context(a, ty, context)?)
        } else {
            return Err(invalid());
        }
    }
    Ok(Bound {
        kind: Kind::BitString(op, bound),
        ty,
        label: if name.starts_with(char::is_alphabetic) {
            name
        } else {
            "?column?"
        }
        .into(),
    })
}

fn join(parts: &[&str]) -> Result<Value> {
    if parts.iter().map(|p| p.len()).sum::<usize>() > MAX as usize {
        return Err(SqlError::new("54000", "bit string too long"));
    }
    Ok(Value::Bits(parts.concat()))
}

fn negative_length() -> SqlError {
    SqlError::new("22011", "negative substring length not allowed")
}

pub(super) fn evaluate(op: Op, args: &[Value]) -> Result<Value> {
    use Value::{Bits, Integer};
    if args.contains(&Value::Null) {
        return Ok(Value::Null);
    }
    let invalid = || SqlError::new("XX000", "invalid bit arguments");
    let [Bits(a), rest @ ..] = args else {
        return Err(invalid());
    };
    let len = a.len() as i64;
    match (op, rest) {
        (Op::Length, []) => Ok(Integer(len)),
        (Op::Count, []) => Ok(Integer(a.bytes().filter(|&b| b == b'1').count() as i64)),
        // ASCII '0' and '1' differ only in their low bit.
        (Op::Not, []) => Ok(Bits(a.bytes().map(|b| char::from(b ^ 1)).collect())),
        (Op::And | Op::Or | Op::Xor, [Bits(b)]) => {
            let (name, combine): (&str, fn(u8, u8) -> u8) = match op {
                Op::And => ("AND", |x, y| x & y),
                Op::Or => ("OR", |x, y| x | y),
                _ => ("XOR", |x, y| (x ^ y) + b'0'),
            };
            if a.len() != b.len() {
                return Err(SqlError::new(
                    "22026",
                    format!("cannot {name} bit strings of different sizes"),
                ));
            }
            Ok(Bits(
                a.bytes()
                    .zip(b.bytes())
                    .map(|(x, y)| char::from(combine(x, y)))
                    .collect(),
            ))
        }
        (Op::Concat, [Bits(b)]) => join(&[a, b]),
        (Op::Left | Op::Right, [Integer(n)]) => {
            let shift = (*n).clamp(-len, len);
            let n = shift.unsigned_abs() as usize;
            let zeros = "0".repeat(n);
            if (op == Op::Left) == (shift >= 0) {
                join(&[&a[n..], &zeros])
            } else {
                join(&[&zeros, &a[..a.len() - n]])
            }
        }
        (Op::Position, [Bits(b)]) => Ok(Integer(if a.is_empty() {
            0
        } else {
            a.find(b).map_or(0, |n| n as i64 + 1)
        })),
        (Op::Get | Op::Set, [Integer(i), tail @ ..]) => {
            if !(0..len).contains(i) {
                return Err(SqlError::new(
                    "2202E",
                    format!("bit index {i} out of valid range (0..{})", len - 1),
                ));
            }
            let i = *i as usize;
            match tail {
                [] => Ok(Integer(i64::from(a.as_bytes()[i] - b'0'))),
                [Integer(bit @ (0 | 1))] => {
                    join(&[&a[..i], if *bit == 1 { "1" } else { "0" }, &a[i + 1..]])
                }
                _ => Err(SqlError::new("22023", "new bit must be 0 or 1")),
            }
        }
        (Op::Substring, [Integer(start), tail @ ..]) => {
            let from = (start - 1).clamp(0, len) as usize;
            let to = match tail {
                [] => a.len(),
                [Integer(n)] if *n < 0 => return Err(negative_length()),
                [Integer(n)] => (start - 1 + n).clamp(0, len) as usize,
                _ => return Err(invalid()),
            };
            Ok(Bits(a[from..to].into()))
        }
        (Op::Overlay, [Bits(b), Integer(start), tail @ ..]) => {
            if *start <= 0 {
                return Err(negative_length());
            }
            let n = match tail {
                [] => b.len() as i64,
                [Integer(n)] => *n,
                _ => return Err(invalid()),
            };
            if start + n > i64::from(i32::MAX) {
                return Err(SqlError::new("22003", "integer out of range"));
            }
            let from = (start - 1).min(len) as usize;
            let to = (start + n - 1).clamp(0, len) as usize;
            join(&[&a[..from], b, &a[to..]])
        }
        _ => Err(invalid()),
    }
}
