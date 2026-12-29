// Numeric normalization, Unicode handling and container comparison follow
// PostgreSQL 18.7 numeric.c, jsonapi.c and jsonb_util.c.
// Portions Copyright (c) 1996-2026, PostgreSQL Global Development Group
// Portions Copyright (c) 1994, Regents of the University of California
// Permission to use, copy, modify, and distribute this software and its
// documentation for any purpose, without fee, and without a written agreement
// is hereby granted, provided that the above copyright notice and this
// paragraph and the following two paragraphs appear in all copies.
// IN NO EVENT SHALL THE UNIVERSITY OF CALIFORNIA BE LIABLE TO ANY PARTY FOR
// DIRECT, INDIRECT, SPECIAL, INCIDENTAL, OR CONSEQUENTIAL DAMAGES, INCLUDING
// LOST PROFITS, ARISING OUT OF THE USE OF THIS SOFTWARE AND ITS DOCUMENTATION,
// EVEN IF THE UNIVERSITY OF CALIFORNIA HAS BEEN ADVISED OF THE POSSIBILITY OF
// SUCH DAMAGE.
// THE UNIVERSITY OF CALIFORNIA SPECIFICALLY DISCLAIMS ANY WARRANTIES, INCLUDING,
// BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
// A PARTICULAR PURPOSE. THE SOFTWARE PROVIDED HEREUNDER IS ON AN "AS IS" BASIS,
// AND THE UNIVERSITY OF CALIFORNIA HAS NO OBLIGATIONS TO PROVIDE MAINTENANCE,
// SUPPORT, UPDATES, ENHANCEMENTS, OR MODIFICATIONS.

use super::types::{Result, SqlError};
use std::cmp::Ordering;
pub(super) const MAX_SCALE: u16 = 16383;
pub(super) const MAX_BEFORE_DECIMAL: i32 = 131072;

#[derive(Clone, Debug)]
pub(super) struct Number {
    pub(super) negative: bool,
    // Significant decimal digits, without leading or trailing zeros. Empty is
    // zero. The decimal point is measured from the first significant digit.
    pub(super) digits: String,
    pub(super) point: i32,
    pub(super) scale: u16,
}

pub(super) fn numeric_overflow() -> SqlError {
    SqlError::new("22003", "value overflows numeric format")
}

impl Number {
    pub(super) fn input(text: &str) -> Result<Self> {
        let negative = text.starts_with('-');
        let text = text.strip_prefix('-').unwrap_or(text);
        let (mantissa, exponent) = match text.find(['e', 'E']) {
            Some(index) => {
                let exponent = &text[index + 1..];
                let negative = exponent.starts_with('-');
                let exponent = exponent.strip_prefix(['-', '+']).unwrap_or(exponent);
                let mut magnitude = 0i64;
                for digit in exponent.bytes() {
                    magnitude = magnitude * 10 + (digit - b'0') as i64;
                    if magnitude > i32::MAX as i64 / 2 {
                        return Err(numeric_overflow());
                    }
                }
                (
                    &text[..index],
                    if negative { -magnitude } else { magnitude },
                )
            }
            None => (text, 0),
        };
        let point = mantissa.find('.').unwrap_or(mantissa.len());
        let fraction = if point < mantissa.len() {
            mantissa.len() - point - 1
        } else {
            0
        };
        let scale = (fraction as i64 - exponent).max(0);
        if scale > MAX_SCALE as i64 {
            return Err(numeric_overflow());
        }
        let digits: String = mantissa.chars().filter(|ch| *ch != '.').collect();
        let Some(first) = digits.bytes().position(|digit| digit != b'0') else {
            return Ok(Self {
                negative: false,
                digits: String::new(),
                point: 0,
                scale: scale as u16,
            });
        };
        let last = digits
            .bytes()
            .rposition(|digit| digit != b'0')
            .expect("nonzero digit");
        let point = point as i64 + exponent - first as i64;
        // PostgreSQL stores the base-10000 weight in a signed 16-bit field.
        let weight = (point - 1).div_euclid(4);
        if !(i16::MIN as i64..=i16::MAX as i64).contains(&weight) {
            return Err(numeric_overflow());
        }
        Ok(Self {
            negative,
            digits: digits[first..=last].to_owned(),
            point: point as i32,
            scale: scale as u16,
        })
    }

    pub(super) fn valid(&self) -> bool {
        if self.scale > MAX_SCALE {
            return false;
        }
        if self.digits.is_empty() {
            return !self.negative && self.point == 0;
        }
        self.point <= MAX_BEFORE_DECIMAL
            && self.point > -(MAX_SCALE as i32)
            && self.digits.len() as i64 <= self.point as i64 + self.scale as i64
            && self.digits.bytes().all(|digit| digit.is_ascii_digit())
            && !self.digits.starts_with('0')
            && !self.digits.ends_with('0')
    }

    pub(super) fn rendered_len(&self) -> usize {
        usize::from(self.negative)
            .saturating_add(self.point.max(1) as usize)
            .saturating_add(if self.scale == 0 {
                0
            } else {
                1 + self.scale as usize
            })
    }

    pub(super) fn write(&self, out: &mut String) {
        if self.negative {
            out.push('-');
        }
        if self.point <= 0 || self.digits.is_empty() {
            out.push('0');
        } else {
            let count = (self.point as usize).min(self.digits.len());
            out.push_str(&self.digits[..count]);
            out.extend(std::iter::repeat_n('0', self.point as usize - count));
        }
        if self.scale > 0 {
            out.push('.');
            for offset in 0..self.scale as i32 {
                let index = self.point + offset;
                let digit = if index < 0 {
                    b'0'
                } else {
                    self.digits
                        .as_bytes()
                        .get(index as usize)
                        .copied()
                        .unwrap_or(b'0')
                };
                out.push(digit as char);
            }
        }
    }

    pub(super) fn compare(&self, other: &Self) -> Ordering {
        match (self.digits.is_empty(), other.digits.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => {
                return if other.negative {
                    Ordering::Greater
                } else {
                    Ordering::Less
                };
            }
            (false, true) => {
                return if self.negative {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
            }
            _ => {}
        }
        if self.negative != other.negative {
            return if self.negative {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        let magnitude = self.point.cmp(&other.point).then_with(|| {
            let length = self.digits.len().max(other.digits.len());
            self.digits
                .bytes()
                .chain(std::iter::repeat(b'0'))
                .take(length)
                .cmp(
                    other
                        .digits
                        .bytes()
                        .chain(std::iter::repeat(b'0'))
                        .take(length),
                )
        });
        if self.negative {
            magnitude.reverse()
        } else {
            magnitude
        }
    }
}
