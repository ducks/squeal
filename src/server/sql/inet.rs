// Parsing and formatting follow PostgreSQL 18.7 inet_net_pton.c and
// inet_net_ntop.c. The ISC-derived routines retain their original license:
// Copyright (c) 2004 by Internet Systems Consortium, Inc. ("ISC")
// Copyright (c) 1996,1999 by Internet Software Consortium.
// Permission to use, copy, modify, and distribute this software for any
// purpose with or without fee is hereby granted, provided that the above
// copyright notice and this permission notice appear in all copies.
// THE SOFTWARE IS PROVIDED "AS IS" AND ISC DISCLAIMS ALL WARRANTIES
// WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
// MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL ISC BE LIABLE FOR
// ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
// WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
// ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT
// OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

use super::types::{Result, SqlError, Type};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Inet {
    family: u8,
    bits: u8,
    address: [u8; 16],
}

impl Inet {
    pub fn masklen(self) -> u8 {
        self.bits
    }

    pub fn contained_by(self, network: Self) -> bool {
        if self.family != network.family || self.bits < network.bits {
            return false;
        }
        let whole = usize::from(network.bits / 8);
        let remaining = network.bits % 8;
        self.address[..whole] == network.address[..whole]
            && (remaining == 0
                || (self.address[whole] ^ network.address[whole]) >> (8 - remaining) == 0)
    }

    pub fn valid(self) -> bool {
        match self.family {
            2 => self.bits <= 32 && self.address[4..].iter().all(|b| *b == 0),
            3 => self.bits <= 128,
            _ => false,
        }
    }

    pub fn output(self, force_mask: bool) -> String {
        let (mut text, max) = if self.family == 2 {
            let a = self.address;
            (format!("{}.{}.{}.{}", a[0], a[1], a[2], a[3]), 32)
        } else {
            (ipv6_output(self.address), 128)
        };
        if force_mask || self.bits != max {
            text.push_str(&format!("/{}", self.bits));
        }
        text
    }

    pub fn binary(self) -> Vec<u8> {
        let len = if self.family == 2 { 4 } else { 16 };
        let mut bytes = vec![self.family, self.bits, 0, len as u8];
        bytes.extend_from_slice(&self.address[..len]);
        bytes
    }
}

impl PartialOrd for Inet {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Inet {
    fn cmp(&self, other: &Self) -> Ordering {
        self.family.cmp(&other.family).then_with(|| {
            let bits = self.bits.min(other.bits);
            let whole = bits as usize / 8;
            let mut order = self.address[..whole].cmp(&other.address[..whole]);
            if order == Ordering::Equal && bits % 8 != 0 {
                let shift = 8 - bits % 8;
                order = (self.address[whole] >> shift).cmp(&(other.address[whole] >> shift));
            }
            order
                .then(self.bits.cmp(&other.bits))
                .then(self.address.cmp(&other.address))
        })
    }
}

pub fn input(text: &str) -> Result<Inet> {
    let parsed = if text.contains(':') {
        ipv6(text.as_bytes())
    } else {
        ipv4(text.as_bytes())
    };
    parsed.ok_or_else(|| {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type inet: \"{text}\""),
        )
    })
}

fn decimal(bytes: &[u8], max: u16, leading_zero: bool) -> Option<u8> {
    if bytes.is_empty() || (!leading_zero && bytes.len() > 1 && bytes[0] == b'0') {
        return None;
    }
    let mut value = 0u16;
    for byte in bytes {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value * 10 + (byte - b'0') as u16;
        if value > max {
            return None;
        }
    }
    Some(value as u8)
}

fn ipv4(bytes: &[u8]) -> Option<Inet> {
    let mut address = [0; 16];
    let mut offset = 0;
    let mut count = 0;
    while bytes.get(offset).is_some_and(u8::is_ascii_digit) {
        let start = offset;
        while bytes.get(offset).is_some_and(u8::is_ascii_digit) {
            offset += 1;
        }
        if count == 4 {
            return None;
        }
        address[count] = decimal(&bytes[start..offset], 255, true)?;
        count += 1;
        match bytes.get(offset) {
            None | Some(b'/') => break,
            Some(b'.') => offset += 1,
            _ => return None,
        }
    }
    let bits = match bytes.get(offset) {
        Some(b'/') => decimal(&bytes[offset + 1..], 32, true)?,
        None if count == 4 => 32,
        _ => return None,
    };
    if count == 0 || bits as usize / 8 > count {
        return None;
    }
    Some(Inet {
        family: 2,
        bits,
        address,
    })
}

fn ipv6(bytes: &[u8]) -> Option<Inet> {
    let has_mask = bytes.contains(&b'/');
    let (bytes, bits) = match bytes.iter().position(|b| *b == b'/') {
        Some(index) => (&bytes[..index], decimal(&bytes[index + 1..], 128, false)?),
        None => (bytes, 128),
    };
    let mut address = [0u8; 16];
    let mut offset = 0;
    if bytes.first() == Some(&b':') {
        offset = 1;
        if bytes.get(offset) != Some(&b':') {
            return None;
        }
    }
    let mut token = offset;
    let mut len = 0;
    let mut colon = None;
    let mut digits = 0;
    let mut value = 0u16;
    while let Some(&byte) = bytes.get(offset) {
        offset += 1;
        if byte.is_ascii_hexdigit() {
            digits += 1;
            if digits > 4 {
                return None;
            }
            value = (value << 4) | (byte as char).to_digit(16)? as u16;
        } else if byte == b':' {
            token = offset;
            if digits == 0 {
                if colon.is_some() {
                    return None;
                }
                colon = Some(len);
                continue;
            }
            if (offset == bytes.len() && !has_mask) || len + 2 > 16 {
                return None;
            }
            address[len..len + 2].copy_from_slice(&value.to_be_bytes());
            len += 2;
            digits = 0;
            value = 0;
        } else if byte == b'.' && len + 4 <= 16 {
            let parts: Vec<_> = bytes[token..].split(|b| *b == b'.').collect();
            if parts.len() > 4 {
                return None;
            }
            for (index, part) in parts.iter().enumerate() {
                // PostgreSQL's embedded-IPv4 reader accepts empty interior
                // octets, but requires a final digit and rejects leading zeros.
                address[len + index] = if part.is_empty() && (index + 1 < parts.len() || has_mask) {
                    0
                } else {
                    decimal(part, 255, false)?
                };
            }
            len += 4;
            digits = 0;
            break;
        } else {
            return None;
        }
    }
    if digits != 0 {
        if len + 2 > 16 {
            return None;
        }
        address[len..len + 2].copy_from_slice(&value.to_be_bytes());
        len += 2;
    }
    if let Some(start) = colon {
        if len == 16 {
            return None;
        }
        address.copy_within(start..len, 16 - (len - start));
        address[start..16 - (len - start)].fill(0);
        len = 16;
    }
    if len != 16 {
        return None;
    }
    Some(Inet {
        family: 3,
        bits,
        address,
    })
}

fn ipv6_output(address: [u8; 16]) -> String {
    let words: Vec<_> = address
        .chunks_exact(2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .collect();
    let (mut best_start, mut best_len) = (0, 0);
    let mut i = 0;
    while i < 8 {
        if words[i] != 0 {
            i += 1;
            continue;
        }
        let start = i;
        while i < 8 && words[i] == 0 {
            i += 1;
        }
        if i - start > best_len {
            best_start = start;
            best_len = i - start;
        }
    }
    if best_len < 2 {
        best_len = 0;
    }
    let mut text = String::new();
    for i in 0..8 {
        if best_len > 0 && i >= best_start && i < best_start + best_len {
            if i == best_start {
                text.push(':');
            }
            continue;
        }
        if i != 0 {
            text.push(':');
        }
        if i == 6 && best_start == 0 && (best_len == 6 || (best_len == 5 && words[5] == 0xffff)) {
            text.push_str(&format!(
                "{}.{}.{}.{}",
                address[12], address[13], address[14], address[15]
            ));
            break;
        }
        text.push_str(&format!("{:x}", words[i]));
    }
    if best_len > 0 && best_start + best_len == 8 {
        text.push(':');
    }
    text
}

pub fn decode(bytes: &[u8]) -> Result<Inet> {
    let short = || SqlError::new("08P01", "insufficient data left in message");
    let family = *bytes.first().ok_or_else(short)?;
    let (size, max) = match family {
        2 => (4, 32),
        3 => (16, 128),
        _ => {
            return Err(SqlError::new(
                "22P03",
                "invalid address family in external \"inet\" value",
            ));
        }
    };
    let bits = *bytes.get(1).ok_or_else(short)?;
    if bits > max {
        return Err(SqlError::new(
            "22P03",
            "invalid bits in external \"inet\" value",
        ));
    }
    let len = *bytes.get(3).ok_or_else(short)?;
    if len != size {
        return Err(SqlError::new(
            "22P03",
            "invalid length in external \"inet\" value",
        ));
    }
    let raw = bytes.get(4..4 + size as usize).ok_or_else(short)?;
    if bytes.len() != 4 + size as usize {
        return Err(SqlError::new(
            "22P03",
            "incorrect binary data format in bind parameter",
        ));
    }
    let mut address = [0; 16];
    address[..size as usize].copy_from_slice(raw);
    Ok(Inet {
        family,
        bits,
        address,
    })
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if source != Type::Inet && target != Type::Inet {
        return Ok(());
    }
    if matches!(
        (source, target),
        (Type::Inet, Type::Inet | Type::Text | Type::Name)
            | (Type::Unknown | Type::Text | Type::Name, Type::Inet)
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

impl Inet {
    pub fn bit(self, n: u8) -> bool {
        self.address[n as usize / 8] & (128 >> (n % 8)) != 0
    }
    pub fn width(self) -> u8 {
        if self.family == 2 { 32 } else { 128 }
    }
    pub fn same_family(self, b: Self) -> bool {
        self.family == b.family
    }
    fn number(self) -> u128 {
        u128::from_be_bytes(self.address) >> (128 - self.width())
    }
    fn max(self) -> u128 {
        u128::MAX >> (128 - self.width())
    }
    fn prefix(self) -> u128 {
        self.max() ^ (self.max().checked_shr(u32::from(self.bits)).unwrap_or(0))
    }
    fn with_number(self, n: u128) -> Self {
        Self {
            address: (n << (128 - self.width())).to_be_bytes(),
            ..self
        }
    }
    pub fn host(self) -> Self {
        Self {
            bits: self.width(),
            ..self
        }
    }
    pub fn network(self) -> Self {
        self.with_number(self.number() & self.prefix())
    }
    pub fn broadcast(self) -> Self {
        self.with_number(self.number() | (self.max() ^ self.prefix()))
    }
    pub fn mask(self, host: bool) -> Self {
        self.with_number(self.prefix() ^ if host { self.max() } else { 0 })
            .host()
    }
    pub fn set(self, n: i64) -> Result<Self> {
        let n = if n == -1 { i64::from(self.width()) } else { n };
        if !(0..=i64::from(self.width())).contains(&n) {
            return Err(SqlError::new("22023", format!("invalid mask length: {n}")));
        }
        Ok(Self {
            bits: n as u8,
            ..self
        })
    }
    pub fn merge(self, b: Self) -> Result<Self> {
        if !self.same_family(b) {
            return Err(SqlError::new(
                "22023",
                "cannot merge addresses from different families",
            ));
        }
        let common = (u128::from_be_bytes(self.address) ^ u128::from_be_bytes(b.address))
            .leading_zeros() as u8;
        Ok(Self {
            bits: common.min(self.bits).min(b.bits),
            ..self
        }
        .network())
    }
    pub fn abbrev(self) -> String {
        if self.family != 2 {
            return self.output(true);
        }
        let end = usize::from(self.bits.div_ceil(8).max(1));
        format!(
            "{}/{}",
            self.address[..end]
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join("."),
            self.bits
        )
    }
    pub fn complement(self) -> Self {
        self.with_number(self.number() ^ self.max())
    }
    pub fn combine(self, b: Self, and: bool) -> Result<Self> {
        if !self.same_family(b) {
            return Err(SqlError::new(
                "22023",
                if and {
                    "cannot AND inet values of different sizes"
                } else {
                    "cannot OR inet values of different sizes"
                },
            ));
        }
        let n = if and {
            self.number() & b.number()
        } else {
            self.number() | b.number()
        };
        Ok(Self {
            bits: self.bits.max(b.bits),
            ..self.with_number(n)
        })
    }
    pub fn offset(self, n: i128) -> Result<Self> {
        self.number()
            .checked_add_signed(n)
            .filter(|&x| x <= self.max())
            .map(|n| self.with_number(n))
            .ok_or_else(overflow)
    }
    pub fn distance(self, b: Self) -> Result<i64> {
        if !self.same_family(b) {
            return Err(SqlError::new(
                "22023",
                "cannot subtract inet values of different sizes",
            ));
        }
        let (x, y) = (self.number(), b.number());
        let diff = i128::try_from(x.abs_diff(y)).map_err(|_| overflow())?;
        i64::try_from(if x < y { -diff } else { diff }).map_err(|_| overflow())
    }
}
fn overflow() -> SqlError {
    SqlError::new("22003", "result is out of range")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masks_are_compared_before_host_bits() {
        assert!(input("10.255.255.255/8").unwrap() < input("10.0.0.0/16").unwrap());
        assert!(input("255.255.255.255").unwrap() < input("::").unwrap());
        assert_eq!(input("127.1/8").unwrap().output(false), "127.1.0.0/8");
        assert_eq!(
            input("::ffff:192.0.2.1").unwrap().output(false),
            "::ffff:192.0.2.1"
        );
        for value in ["10.0.0.1", "::", "::ffff:192.0.2.1/64", "2001:db8::f/0"] {
            let value = input(value).unwrap();
            assert!(value.valid());
            assert_eq!(decode(&value.binary()).unwrap(), value);
        }
        assert!(
            !Inet {
                family: 2,
                bits: 33,
                address: [0; 16]
            }
            .valid()
        );
        assert!(
            !Inet {
                family: 3,
                bits: 129,
                address: [0; 16]
            }
            .valid()
        );
        assert!(
            !Inet {
                family: 5,
                bits: 0,
                address: [0; 16]
            }
            .valid()
        );
    }
}
