//! Decimal division and square root with one final rounding step.
use super::*;
use num_bigint::BigUint;

#[derive(Clone, Copy, PartialEq)]
pub(in crate::sql) enum Division {
    Decimal,
    Integral,
    Remainder,
    RoundedInteger,
}

impl Numeric {
    pub(in crate::sql) fn divide_integer(&self, divisor: i64) -> Result<Self> {
        self.divide(&input(&divisor.to_string())?, Division::Decimal)
    }

    pub(in crate::sql) fn divide_rounded(&self, divisor: i64) -> Result<Self> {
        self.divide(&input(&divisor.to_string())?, Division::RoundedInteger)
    }

    pub(in crate::sql) fn divide(&self, divisor: &Self, mode: Division) -> Result<Self> {
        if self.is_nan() || divisor.is_nan() {
            return Ok(Self(NaN));
        }
        if divisor.zero() {
            return Err(SqlError::new("22012", "division by zero"));
        }
        if self.is_infinite() {
            return Ok(if mode == Division::Remainder || divisor.is_infinite() {
                Self(NaN)
            } else {
                Self::infinity(self.negative() != divisor.negative())
            });
        }
        let (Finite(a), Finite(b)) = (&self.0, &divisor.0) else {
            // The divisor is infinite.
            return if mode == Division::Remainder {
                Ok(self.clone())
            } else {
                input("0")
            };
        };

        // Equalize input scales for the remainder. For a quotient, shift
        // the numerator by the output scale as well. The division scale is at most 1000.
        let common = a.scale.max(b.scale);
        let scale = match mode {
            Division::Decimal => division_scale(a, b),
            Division::Remainder => common,
            Division::Integral | Division::RoundedInteger => 0,
        };
        let shift = if mode == Division::Remainder {
            0
        } else {
            scale
        };
        // Cancel shared implicit zeros before bigint conversion. For example
        // 6e131071 / 1e131071 needs only a handful of significant digits.
        let left = a.point + i32::from(common + shift);
        let right = b.point + i32::from(common);
        let cancel = if mode == Division::Remainder {
            0
        } else {
            (left - a.digits.len() as i32).min(right - b.digits.len() as i32)
        };
        check_work((left.max(right) - cancel) as usize)?;
        let numerator = shifted(a, left - cancel);
        let denominator = shifted(b, right - cancel);
        let magnitude = match mode {
            Division::Remainder => numerator % denominator,
            Division::Integral => numerator / denominator,
            Division::Decimal | Division::RoundedInteger => {
                // Ties go away from zero. Apply the sign after rounding.
                (numerator + (&denominator >> 1usize)) / denominator
            }
        };
        let negative = a.negative ^ (mode != Division::Remainder && b.negative);
        Self::from_coefficient(magnitude, negative, scale)
    }

    pub(super) fn square_root(self) -> Result<Self> {
        if self.negative() {
            return Err(SqlError::new(
                "2201F",
                "cannot take square root of a negative number",
            ));
        }
        let Finite(n) = &self.0 else { return Ok(self) };
        // PG estimates the number of whole digits from the base-10000 weight.
        let weight = if self.zero() {
            0
        } else {
            (n.point - 1).div_euclid(4)
        };
        let scale = (15 - 2 * weight).max(i32::from(n.scale)).min(1000) as u16;
        Self::root_at_scale(n, scale)
    }

    pub(super) fn root_at_scale(n: &Number, scale: u16) -> Result<Self> {
        // floor(2 * sqrt(n) * 10^scale) includes the half-unit needed
        // for rounding. Flooring the radicand preserves the integer root.
        let source_scale = n.scale.max(2 * scale);
        check_work((n.point + i32::from(source_scale)) as usize)?;
        let mut radicand = coefficient(n, source_scale) << 2usize;
        if source_scale > 2 * scale {
            radicand /= BigUint::from(10u8).pow(u32::from(source_scale - 2 * scale));
        }
        let magnitude = (radicand.sqrt() + 1u8) >> 1usize;
        Self::from_coefficient(magnitude, false, scale)
    }

    pub(super) fn from_coefficient(magnitude: BigUint, negative: bool, scale: u16) -> Result<Self> {
        let result = Self::intermediate(magnitude, negative, scale);
        if !result.valid() {
            return Err(numeric_overflow());
        }
        Ok(result)
    }

    // Aggregates can have a wide numerator. Validate the final quotient
    // before it becomes a SQL value.
    pub(super) fn intermediate(magnitude: BigUint, negative: bool, scale: u16) -> Self {
        let digits = magnitude.to_str_radix(10);
        let zero = digits == "0";
        Self(Finite(Number {
            digits: digits.trim_end_matches('0').to_owned(),
            point: if zero {
                0
            } else {
                digits.len() as i32 - i32::from(scale)
            },
            negative: negative && !zero,
            scale,
        }))
    }
}

pub(super) fn coefficient(n: &Number, scale: u16) -> BigUint {
    shifted(n, n.point + i32::from(scale))
}

fn shifted(n: &Number, width: i32) -> BigUint {
    if n.digits.is_empty() {
        return BigUint::default();
    }
    let shift = width - n.digits.len() as i32;
    debug_assert!(shift >= 0);
    let digits = BigUint::parse_bytes(n.digits.as_bytes(), 10).expect("validated decimal digits");
    digits * BigUint::from(10u8).pow(shift as u32)
}

// PostgreSQL's select_div_scale estimates quotient magnitude from the
// first group of four decimal digits, including implied trailing zeros.
fn division_scale(a: &Number, b: &Number) -> u16 {
    fn leading(n: &Number) -> (i32, u16) {
        if n.digits.is_empty() {
            return (0, 0);
        }
        let weight = (n.point - 1).div_euclid(4);
        let width = (n.point - weight * 4) as usize;
        let first = n
            .digits
            .bytes()
            .chain(std::iter::repeat(b'0'))
            .take(width)
            .fold(0u16, |v, d| v * 10 + u16::from(d - b'0'));
        (weight, first)
    }
    let (wa, x) = leading(a);
    let (wb, y) = leading(b);
    let weight = wa - wb - i32::from(x <= y);
    (16 - 4 * weight)
        .max(i32::from(a.scale.max(b.scale)))
        .min(1000) as u16
}
