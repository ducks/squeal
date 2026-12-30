//! Regression exports for pg_wchar conversions. These intentionally do not
//! validate continuation bytes. Incomplete trailing units are dropped.
use crate::sql::{
    array::{Array, Dimension, Element},
    raw_text,
    types::*,
};

#[derive(Clone, Copy)]
enum Family {
    Single,
    Utf8,
    Euc { ss2: usize },
    Mule,
}

fn family(name: &str) -> Option<Family> {
    if name.len() >= 64 {
        return None;
    }
    let key: String = name
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|b| b.to_ascii_lowercase() as char)
        .collect();
    match key.as_str() {
        "utf8" | "unicode" => Some(Family::Utf8),
        "eucjp" | "euckr" | "eucjis2004" => Some(Family::Euc { ss2: 2 }),
        "euccn" => Some(Family::Euc { ss2: 3 }),
        "euctw" => Some(Family::Euc { ss2: 4 }),
        "muleinternal" => Some(Family::Mule),
        "abc" | "alt" | "koi8" | "koi8r" | "koi8u" | "sqlascii" | "tcvn" | "tcvn5712" | "vscii"
        | "win" => Some(Family::Single),
        s if s
            .strip_prefix("windows")
            .or_else(|| s.strip_prefix("win"))
            .is_some_and(|n| {
                matches!(
                    n,
                    "866"
                        | "874"
                        | "1250"
                        | "1251"
                        | "1252"
                        | "1253"
                        | "1254"
                        | "1255"
                        | "1256"
                        | "1257"
                        | "1258"
                )
            }) =>
        {
            Some(Family::Single)
        }
        s if s
            .strip_prefix("latin")
            .or_else(|| s.strip_prefix("iso8859"))
            .is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "10"
                )
            }) =>
        {
            Some(Family::Single)
        }
        "iso885913" | "iso885914" | "iso885915" | "iso885916" => Some(Family::Single),
        _ => None,
    }
}

pub(super) fn valid(name: &str) -> Value {
    Value::Bool(family(name).is_some())
}

fn encoding(name: &str) -> Result<Family> {
    family(name).ok_or_else(|| SqlError::new("XX000", format!("unknown encoding name: {name}")))
}

impl Family {
    fn width(self, b: u8) -> usize {
        match self {
            Self::Single => 1,
            Self::Utf8 => raw_text::width(b),
            Self::Euc { ss2 } => match b {
                0x8e => ss2,
                0x8f => 3,
                128.. => 2,
                _ => 1,
            },
            Self::Mule => match b {
                0x81..=0x8d => 2,
                0x90..=0x9b => 3,
                0x9c..=0x9d => 4,
                _ => 1,
            },
        }
    }
    fn decode(self, b: &[u8]) -> u32 {
        match self {
            Self::Utf8 => raw_text::decode(b),
            Self::Mule => match b {
                [hi, lo] | [0x9a | 0x9b, hi, lo] => u32::from_be_bytes([0, *hi, 0, *lo]),
                [_, hi, mid, lo] => u32::from_be_bytes([0, *hi, *mid, *lo]),
                _ => packed(b),
            },
            _ => packed(b),
        }
    }

    fn encode(self, n: u32, out: &mut Vec<u8>) {
        let [_, hi, mid, lo] = n.to_be_bytes();
        match self {
            Self::Single => out.push(lo),
            Self::Euc { .. } => {
                out.extend_from_slice(&n.to_be_bytes()[(n.leading_zeros() / 8) as usize..])
            }
            Self::Mule => match hi {
                0x81..=0x8d => out.extend([hi, lo]),
                0x90..=0x99 => out.extend([hi, mid, lo]),
                0xa0..=0xef => out.extend([if hi < 0xe0 { 0x9a } else { 0x9b }, hi, lo]),
                0xf0..=0xfe => out.extend([if hi < 0xf5 { 0x9c } else { 0x9d }, hi, mid, lo]),
                _ => out.push(lo),
            },
            Self::Utf8 => {
                // Wide units can exceed char::MAX, including on round trips.
                let (prefix, tails) = match n {
                    0..=127 => {
                        out.push(lo);
                        return;
                    }
                    128..=2047 => (0xc0, 1),
                    2048..=65535 => (0xe0, 2),
                    _ => (0xf0, 3),
                };
                out.push(prefix | (n >> (6 * tails)) as u8);
                for i in (0..tails).rev() {
                    out.push(0x80 | ((n >> (6 * i)) as u8 & 63));
                }
            }
        }
    }
}

fn packed(b: &[u8]) -> u32 {
    b.iter().fold(0, |v, &x| v << 8 | u32::from(x))
}

pub(super) fn to_wide(name: &str, value: &Value) -> Result<Value> {
    let enc = encoding(name)?;
    let mut b = raw_text::bytes(value)?;
    let mut values = Vec::new();
    while let Some(&lead) = b.first().filter(|&&x| x != 0) {
        let width = enc.width(lead);
        if width > b.len() {
            break;
        }
        if values.len() == super::super::array::MAX_ELEMENTS {
            return Err(SqlError::new("54000", "too many array elements"));
        }
        values.push(Value::Integer(i64::from(enc.decode(&b[..width]) as i32)));
        b = &b[width..];
    }
    let length = values.len();
    let dimensions = if length == 0 {
        vec![]
    } else {
        vec![Dimension { length, lower: 1 }]
    };
    Ok(Value::Array(Box::new(Array {
        element: Element::Int4,
        dimensions,
        values,
    })))
}

pub(super) fn from_wide(name: &str, array: &Array) -> Result<Value> {
    let enc = encoding(name)?;
    let mut bytes = Vec::new();
    if array.values.contains(&Value::Null) {
        return Err(SqlError::new("XX000", "unexpected NULL in array"));
    }
    for item in &array.values {
        let Value::Integer(n) = item else {
            return Err(SqlError::new("XX000", "expected int4 array"));
        };
        if *n == 0 {
            break;
        }
        enc.encode(*n as u32, &mut bytes);
    }
    Ok(raw_text::datum(bytes))
}
