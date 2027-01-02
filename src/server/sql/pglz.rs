use super::types::*;

const LIMIT: usize = 4 * 1024 * 1024;

fn bucket(bytes: &[u8], mask: usize) -> usize {
    let signed = |i: usize| bytes[i] as i8 as usize;
    let hash = if bytes.len() < 4 {
        signed(0)
    } else {
        (signed(0) << 6) ^ (signed(1) << 4) ^ (signed(2) << 2) ^ signed(3)
    };
    hash & mask
}

// PGLZ_strategy_always, with a ring of history links for the 12-bit distance.
pub(super) fn compress(input: &[u8]) -> Result<Value> {
    encode(input, false)
}

pub(super) fn compressed_size(input: &[u8]) -> Option<usize> {
    if input.len() < 32 {
        return None;
    }
    match encode(input, true).ok()? {
        Value::Bytes(bytes) => Some(bytes.len() + 8),
        _ => None,
    }
}

fn encode(input: &[u8], toast: bool) -> Result<Value> {
    let max = if toast {
        input.len().saturating_mul(75) / 100
    } else {
        input.len()
    };
    let mut found = false;
    if input.len() > LIMIT {
        return Err(SqlError::new("54000", "compression input too large"));
    }
    let size = match input.len() {
        0..128 => 512,
        128..256 => 1024,
        256..512 => 2048,
        512..1024 => 4096,
        _ => 8192,
    };
    let mut heads = vec![usize::MAX; size];
    let mut links = vec![usize::MAX; 4096];
    let mut pos = 0;
    let mut out = Vec::with_capacity(input.len());
    let mut work = 0;
    while pos < input.len() {
        let control = out.len();
        out.push(0);
        for bit in 0..8 {
            if pos == input.len() {
                break;
            }
            if out.len() >= max || (toast && !found && out.len() >= 1024) {
                return Ok(Value::Null);
            }
            let mut prev = heads[bucket(&input[pos..], size - 1)];
            let mut good = 128;
            let mut best = 0;
            let mut distance = 0;
            while prev < pos && pos - prev < 4095 {
                let mut len = 0;
                while len < 273 && pos + len < input.len() && input[prev + len] == input[pos + len]
                {
                    len += 1;
                }
                work += 1 + len;
                if work > 64 * 1024 * 1024 {
                    return Err(SqlError::new("54000", "compression search limit exceeded"));
                }
                if len > best {
                    best = len;
                    distance = pos - prev;
                }
                if best >= good {
                    break;
                }
                good -= good * if toast { 10 } else { 6 } / 100;
                prev = links[prev % 4096];
            }
            let consumed = if best < 3 {
                out.push(input[pos]);
                1
            } else {
                found = true;
                out[control] |= 1 << bit;
                out.push(((distance >> 8) << 4 | (best - 3).min(15)) as u8);
                out.push(distance as u8);
                if best >= 18 {
                    out.push((best - 18) as u8);
                }
                best
            };
            for i in pos..pos + consumed {
                let head = &mut heads[bucket(&input[i..], size - 1)];
                links[i % 4096] = *head;
                *head = i;
            }
            pos += consumed;
        }
    }
    Ok(if out.len() < max {
        Value::Bytes(out)
    } else {
        Value::Null
    })
}

pub(super) fn decompress(input: &[u8], size: i64, complete: bool) -> Result<Value> {
    let size = usize::try_from(size)
        .map_err(|_| SqlError::new("XX000", "rawsize must not be negative"))?;
    if size > LIMIT {
        return Err(SqlError::new("54000", "decompression output too large"));
    }
    let invalid = || SqlError::new("XX000", "pglz_decompress failed");
    let mut out = Vec::new();
    let mut bytes = input.iter().copied();
    while out.len() < size {
        let Some(control) = bytes.next() else {
            break;
        };
        for bit in 0..8 {
            if out.len() == size {
                break;
            }
            let Some(first) = bytes.next() else {
                break;
            };
            if control & (1 << bit) == 0 {
                out.push(first);
                continue;
            }
            let offset = ((first as usize & 240) << 4) | bytes.next().ok_or_else(invalid)? as usize;
            let mut len = 3 + (first as usize & 15);
            if len == 18 {
                len += bytes.next().ok_or_else(invalid)? as usize;
            }
            if offset == 0 || offset > out.len() {
                return Err(invalid());
            }
            for _ in 0..len.min(size - out.len()) {
                out.push(out[out.len() - offset]);
            }
        }
    }
    if complete && (out.len() != size || bytes.len() != 0) {
        return Err(invalid());
    }
    Ok(Value::Bytes(out))
}
