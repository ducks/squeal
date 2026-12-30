//! Bytea functions operate on the original octets, independently of bytea_output.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha224, Sha256, Sha384, Sha512};

pub(super) fn unary(f: Function, data: &[u8]) -> Result<Value> {
    const IEEE: [u32; 256] = crc_table(0xedb8_8320);
    const CASTAGNOLI: [u32; 256] = crc_table(0x82f6_3b78);
    Ok(match f {
        Function::Sha224 => Value::Bytes(Sha224::digest(data).to_vec()),
        Function::Sha256 => Value::Bytes(Sha256::digest(data).to_vec()),
        Function::Sha384 => Value::Bytes(Sha384::digest(data).to_vec()),
        Function::Sha512 => Value::Bytes(Sha512::digest(data).to_vec()),
        Function::Crc32 => Value::Integer(crc(data, &IEEE)),
        Function::Crc32c => Value::Integer(crc(data, &CASTAGNOLI)),
        Function::BitCount => Value::Integer(data.iter().map(|b| i64::from(b.count_ones())).sum()),
        _ => return Err(SqlError::new("XX000", "invalid bytea function")),
    })
}

// The two reflected CRCs use the same initial and final complements.
const fn crc_table(polynomial: u32) -> [u32; 256] {
    let mut table = [0; 256];
    let mut n = 0;
    while n < table.len() {
        let mut v = n as u32;
        let mut i = 0;
        while i < 8 {
            v = (v >> 1) ^ if v & 1 == 1 { polynomial } else { 0 };
            i += 1;
        }
        table[n] = v;
        n += 1;
    }
    table
}

fn crc(data: &[u8], table: &[u32; 256]) -> i64 {
    let mut crc = u32::MAX;
    for &b in data {
        crc = (crc >> 8) ^ table[usize::from(crc as u8 ^ b)];
    }
    i64::from(!crc)
}

pub(super) fn access(f: Function, data: &[u8], index: i64, new: &[Value]) -> Result<Value> {
    // Bytea numbers bits from the least significant end of each byte.
    let bits = matches!(f, Function::GetBit | Function::SetBit);
    let width = if bits { 8 } else { 1 };
    let size = data.len() as i64 * width;
    if !(0..size).contains(&index) {
        return Err(SqlError::new(
            "2202E",
            format!("index {index} out of valid range, 0..{}", size - 1),
        ));
    }
    let offset = (index / width) as usize;
    let mask = 1 << (index % width);
    let byte = data[offset];
    let replacement = match (f, new) {
        (Function::GetBit, []) => return Ok(Value::Integer(i64::from(byte & mask != 0))),
        (Function::GetByte, []) => return Ok(Value::Integer(i64::from(byte))),
        (Function::SetBit, [Value::Integer(n)]) => match n {
            0 => byte & !mask,
            1 => byte | mask,
            _ => return Err(SqlError::new("22023", "new bit must be 0 or 1")),
        },
        (Function::SetByte, [Value::Integer(n)]) => *n as u8,
        _ => return Err(SqlError::new("XX000", "invalid bytea arguments")),
    };
    let mut output = data.to_vec();
    output[offset] = replacement;
    Ok(Value::Bytes(output))
}

pub(super) fn unknown_encoding(name: &str) -> SqlError {
    SqlError::new("22023", format!("unrecognized encoding: \"{name}\""))
}

pub(super) fn encode(data: &[u8]) -> Result<String> {
    // A full 57-byte chunk produces 76 characters followed by a newline.
    // A final padded quartet never triggers a newline.
    let size = data.len().div_ceil(3) * 4 + data.len() / 57;
    if size > 32 * 1024 * 1024 {
        return Err(SqlError::new(
            "54000",
            "encoded result exceeds 32 MiB limit",
        ));
    }
    let mut output = String::with_capacity(size);
    for chunk in data.chunks(57) {
        STANDARD.encode_string(chunk, &mut output);
        if chunk.len() == 57 {
            output.push('\n');
        }
    }
    Ok(output)
}

pub(super) fn decode(text: &str) -> Result<Vec<u8>> {
    // PostgreSQL accepts noncanonical padding. The first '=' selects how
    // many bytes to emit for this quartet and any subsequent quartets.
    let mut width = 3;
    let mut buffer = 0_u32;
    let mut position = 0;
    let mut output = Vec::with_capacity(text.len() / 4 * 3);
    for c in text.chars() {
        let digit = match c {
            ' ' | '\r' | '\n' | '\t' => continue,
            'A'..='Z' => c as u8 - b'A',
            'a'..='z' => c as u8 - b'a' + 26,
            '0'..='9' => c as u8 - b'0' + 52,
            '+' => 62,
            '/' => 63,
            '=' => {
                if width == 3 {
                    width = match position {
                        2 => 1,
                        3 => 2,
                        _ => {
                            return Err(SqlError::new(
                                "22023",
                                "unexpected \"=\" while decoding base64 sequence",
                            ));
                        }
                    };
                }
                0
            }
            _ => {
                return Err(SqlError::new(
                    "22023",
                    format!("invalid symbol \"{c}\" found while decoding base64 sequence"),
                ));
            }
        };
        buffer = (buffer << 6) | u32::from(digit);
        position += 1;
        if position == 4 {
            output.extend_from_slice(&buffer.to_be_bytes()[1..=width]);
            position = 0;
        }
    }
    if position != 0 {
        return Err(SqlError::new("22023", "invalid base64 end sequence")
            .hint("Input data is missing padding, is truncated, or is otherwise corrupted."));
    }
    Ok(output)
}
