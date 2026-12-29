use super::*;
use num_bigint::BigUint;

impl Numeric {
    pub(super) fn factorial(value: i64) -> Result<Self> {
        // PostgreSQL 18.7 numeric_fac limits n! to 131072 integer digits.
        if value < 0 {
            return Err(SqlError::new(
                "22003",
                "factorial of a negative number is undefined",
            ));
        }
        if value > 32177 {
            return Err(SqlError::new("22003", "value overflows numeric format"));
        }
        fn product(lo: u32, hi: u32) -> BigUint {
            if hi.saturating_sub(lo) < 32 {
                return (lo..=hi).map(BigUint::from).product();
            }
            let mid = (lo + hi) / 2;
            product(lo, mid) * product(mid + 1, hi)
        }
        Self::from_coefficient(product(2, value as u32), false, 0)
    }

    pub(super) fn gcd_lcm(&self, other: &Self, lcm: bool) -> Result<Self> {
        let (Finite(a), Finite(b)) = (&self.0, &other.0) else {
            return Ok(Self(NaN));
        };
        // Both coefficients count units of 10^-scale, so their GCD and
        // LCM have the same unit and neither result needs rounding.
        let scale = a.scale.max(b.scale);
        let a = division::coefficient(a, scale);
        let b = division::coefficient(b, scale);
        if lcm && (a == BigUint::ZERO || b == BigUint::ZERO) {
            return Self::from_coefficient(BigUint::ZERO, false, scale);
        }
        let (mut x, mut y) = (a.clone(), b.clone());
        // Consecutive Fibonacci numbers force many large remainders.
        // Charge each Euclidean step by the size of its dividend.
        let mut budget = 1u64 << 29;
        while y != BigUint::ZERO {
            budget = budget
                .checked_sub(x.bits())
                .ok_or_else(|| SqlError::new("54000", "numeric gcd work limit exceeded"))?;
            let remainder = x % &y;
            (x, y) = (y, remainder);
        }
        Self::from_coefficient(if lcm { (a / x) * b } else { x }, false, scale)
    }
}
