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

use super::discovery::Kind;
use super::types::*;

pub(super) fn parse(kind: Kind, text: &str) -> Result<String> {
    if text.len() > 1024 * 1024 {
        return Err(SqlError::new("54000", "scalar input too long"));
    }
    match kind {
        Kind::Cidr => cidr(text),
        Kind::Macaddr => macaddr(text),
        Kind::Money => cents(text).map(render),
        _ => unreachable!(),
    }
}

fn invalid(ty: &str, input: &str) -> SqlError {
    SqlError::new(
        "22P02",
        format!("invalid input syntax for type {ty}: \"{input}\""),
    )
}

fn cidr(text: &str) -> Result<String> {
    let bad = || invalid("cidr", text);
    let address = if text.contains(':') {
        super::inet::input(text).map_err(|_| bad())?
    } else {
        let (network, mask) = text
            .split_once('/')
            .map_or((text, None), |(a, m)| (a, Some(m)));
        let mut octets = [0u8; 4];
        let count = if let Some(hex) = network
            .strip_prefix("0x")
            .or_else(|| network.strip_prefix("0X"))
        {
            if hex.is_empty() || hex.len() > 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(bad());
            }
            for (i, c) in hex.chars().enumerate() {
                let n = c.to_digit(16).expect("checked hex") as u8;
                octets[i / 2] |= if i % 2 == 0 { n << 4 } else { n };
            }
            hex.len().div_ceil(2)
        } else {
            let mut n = 0;
            for part in network.split('.') {
                if n == 4 || !part.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(bad());
                }
                octets[n] = part.parse().map_err(|_| bad())?;
                n += 1;
            }
            n
        };
        // With no explicit mask, PostgreSQL widens the network class prefix
        // to include all supplied octets. Bare 224 is the multicast block.
        let bits = if let Some(mask) = mask {
            if !mask.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            mask.parse::<u8>().map_err(|_| bad())?
        } else if octets[0] == 224 && count == 1 {
            4
        } else {
            let default = match octets[0] {
                0..=127 | 224..=239 => 8,
                128..=191 => 16,
                192..=223 => 24,
                _ => 32,
            };
            default.max(8 * count as u8)
        };
        let address = std::net::Ipv4Addr::from(octets);
        super::inet::input(&format!("{address}/{bits}")).map_err(|_| bad())?
    };
    let data = address.binary();
    let prefix = usize::from(data[1]);
    if (prefix..(data.len() - 4) * 8).any(|i| data[4 + i / 8] & (128 >> (i % 8)) != 0) {
        return Err(
            SqlError::new("22P02", format!("invalid cidr value: \"{text}\""))
                .detail("Value has bits set to right of mask."),
        );
    }
    Ok(address.output(true))
}

fn macaddr(text: &str) -> Result<String> {
    let bad = || invalid("macaddr", text);
    if text.contains('\0') {
        return Err(bad());
    }
    let input = text.trim_ascii();
    let separator = input.bytes().find(|b| matches!(b, b':' | b'-' | b'.'));
    let (width, separator) = match separator {
        None => (6, '\0'),
        Some(sep) => {
            let groups = input.bytes().filter(|b| *b == sep).count() + 1;
            let width = match (sep, groups) {
                (b':' | b'-', 6) => 1,
                (b'.' | b'-', 3) => 2,
                (b':' | b'-', 2) => 3,
                _ => return Err(bad()),
            };
            (width, char::from(sep))
        }
    };
    let mut bytes = [0u8; 6];
    for (group, part) in input.split(separator).enumerate() {
        let mut rest = part.trim_ascii_start();
        for i in 0..width {
            if width == 1 {
                rest = rest
                    .strip_prefix("0x")
                    .or_else(|| rest.strip_prefix("0X"))
                    .unwrap_or(rest);
            }
            let size = if width == 1 {
                rest.len()
            } else {
                rest.len().min(2)
            };
            let digits = rest.get(..size).ok_or_else(bad)?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(bad());
            }
            bytes[group * width + i] = u8::from_str_radix(digits, 16).map_err(|_| {
                SqlError::new(
                    "22003",
                    format!("invalid octet value in \"macaddr\" value: \"{text}\""),
                )
            })?;
            rest = &rest[size..];
        }
        if !rest.is_empty() {
            return Err(bad());
        }
    }
    let [a, b, c, d, e, f] = bytes;
    Ok(format!("{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}"))
}

pub(super) fn cents(text: &str) -> Result<i64> {
    let overflow = || {
        SqlError::new(
            "22003",
            format!("value \"{text}\" is out of range for type money"),
        )
    };
    fn skip_currency(s: &str) -> &str {
        let s = s.trim_ascii_start();
        s.strip_prefix('$').unwrap_or(s).trim_ascii_start()
    }
    let input = skip_currency(text);
    let mut negative = input.starts_with(['-', '(']);
    let input = skip_currency(input.strip_prefix(['-', '+', '(']).unwrap_or(input));
    let mut chars = input.bytes().peekable();
    let mut cents = 0u64;
    let mut decimal = false;
    let mut precision = 0;
    while let Some(&c) = chars.peek() {
        match c {
            b'0'..=b'9' if precision < 2 => {
                cents = cents
                    .checked_mul(10)
                    .and_then(|n| n.checked_add(u64::from(c - b'0')))
                    .ok_or_else(overflow)?;
                if decimal {
                    precision += 1;
                }
            }
            b',' => {}
            b'.' if !decimal => decimal = true,
            _ => break,
        }
        chars.next();
    }
    cents = cents
        .checked_mul(10u64.pow(2 - precision))
        .ok_or_else(overflow)?;
    if chars.peek().is_some_and(|d| (b'5'..=b'9').contains(d)) {
        cents = cents.checked_add(1).ok_or_else(overflow)?;
    }
    for c in chars.skip_while(u8::is_ascii_digit) {
        match c {
            b'-' => negative = true,
            b')' | b'+' | b'$' => {}
            c if c.is_ascii_whitespace() => {}
            _ => return Err(invalid("money", text)),
        }
    }
    if cents > i64::MAX as u64 + u64::from(negative) {
        return Err(overflow());
    }
    Ok(if negative {
        (cents as i64).wrapping_neg()
    } else {
        cents as i64
    })
}

pub(super) fn render(amount: i64) -> String {
    let negative = amount < 0;
    let cents = amount.unsigned_abs();
    let digits = (cents / 100).to_string();
    let mut result = String::from(if negative && cents != 0 { "-$" } else { "$" });
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            result.push(',');
        }
        result.push(digit);
    }
    result.push_str(&format!(".{:02}", cents % 100));
    result
}
