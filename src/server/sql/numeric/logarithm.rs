// PostgreSQL 18.7 numeric.c determines the display scale from estimates of
// log10(abs(ln(x))). The logarithm itself uses integer fixed-point arithmetic.
use super::*;
use num_bigint::{BigInt, BigUint, Sign};

pub(super) fn weight(x: &Number) -> i32 {
    // Near one use the decimal position of the first nonzero digit of x-1.
    if x.point == 1 && x.digits.as_str() <= "11" {
        return x
            .digits
            .bytes()
            .enumerate()
            .skip(1)
            .find(|(_, b)| *b != b'0')
            .map_or(0, |(i, _)| -(i as i32));
    }
    if x.point == 0 && x.digits.starts_with('9') {
        let nines = x.digits.bytes().take_while(|b| *b == b'9').count();
        return -(nines as i32) - i32::from(x.digits.len() > nines);
    }
    // Read up to two leading base-10000 groups for the scale estimate.
    let count = ((x.point - 1).rem_euclid(4) as usize + 5).min(x.digits.len());
    let head = x.digits[..count].parse::<f64>().expect("decimal digits");
    let exponent = x.point - count as i32;
    (head.ln() + f64::from(exponent) * std::f64::consts::LN_10)
        .abs()
        .log10() as i32
}

fn ten(power: i32) -> BigUint {
    debug_assert!(power >= 0);
    BigUint::from(10u32).pow(power as u32)
}

// Compute 2 atanh(z). Range reduction guarantees 0 <= z <= 1/3,
// so each power shrinks by a factor of at least nine. Discarding a
// term below one unit also bounds the remaining tail.
fn series(mut power: BigUint, bits: usize) -> BigUint {
    let square = (&power * &power) >> bits;
    let mut sum = BigUint::ZERO;
    let mut odd = 1u32;
    while power != BigUint::ZERO {
        sum += &power / odd;
        power = (power * &square) >> bits;
        odd += 2;
    }
    sum << 1
}

// Round ties away from zero. The caller supplies a positive denominator.
pub(super) fn rounded(numerator: BigInt, denominator: BigUint) -> BigInt {
    let absolute = (numerator.magnitude() + (&denominator >> 1)) / denominator;
    BigInt::from_biguint(numerator.sign(), absolute)
}

pub(super) fn ln_scaled(x: &Number, scale: i32) -> Result<BigInt> {
    if x.point == 1 && x.digits == "1" {
        return Ok(BigInt::ZERO);
    }
    if scale > 3100 {
        return Err(SqlError::new("54000", "logarithm precision limit exceeded"));
    }
    // Four bits per decimal digit plus 64 guard bits cover truncation in
    // the series and cancellation of the exponent term for x near one.
    check_work(x.digits.len().max(x.point.max(0) as usize))?;
    let bits = scale as usize * 4 + 64;
    let unit = BigUint::from(1u32) << bits;
    let mut n = BigUint::parse_bytes(x.digits.as_bytes(), 10).expect("decimal digits");
    let shift = x.point - x.digits.len() as i32;
    n *= ten(shift.max(0));
    let mut d = ten((-shift).max(0));
    // Write x = 2^k * (n/d), 1 <= n/d < 2, exactly.
    let mut k = n.bits() as i32 - d.bits() as i32;
    n <<= (-k).max(0) as usize;
    d <<= k.max(0) as usize;
    if n < d {
        n <<= 1;
        k -= 1;
    }
    let z = ((&n - &d) << bits) / (n + d);
    let mut sum = BigInt::from(series(z, bits));
    if k != 0 {
        sum += BigInt::from(series(&unit / 3u32, bits)) * k;
    }
    Ok(rounded(sum * BigInt::from(ten(scale)), unit))
}

fn domain(x: &Numeric) -> Result<()> {
    if x.negative() {
        Err(SqlError::new(
            "2201E",
            "cannot take logarithm of a negative number",
        ))
    } else if x.zero() {
        Err(SqlError::new("2201E", "cannot take logarithm of zero"))
    } else {
        Ok(())
    }
}

impl Numeric {
    pub(in crate::sql) fn logarithm(&self, base: Option<&Self>) -> Result<Self> {
        if self.is_nan() || base.is_some_and(Self::is_nan) {
            return Ok(Self(NaN));
        }
        // For finite inputs PostgreSQL checks the base first. Negative
        // infinity takes precedence even over a zero base.
        if let Some(b) = base.filter(|_| !matches!(self.0, NegativeInfinity)) {
            domain(b)?;
        }
        domain(self)?;
        if base.is_some_and(Self::is_infinite) {
            return if self.is_infinite() {
                Ok(Self(NaN))
            } else {
                input("0")
            };
        }
        let Finite(x) = &self.0 else {
            return Ok(Self(Infinity));
        };
        let wx = weight(x);
        let (digits, scale) = if let Some(Self(Finite(b))) = base {
            let wb = weight(b);
            let estimate = wx - wb;
            let scale = (16 - estimate)
                .max(i32::from(b.scale.max(x.scale)))
                .clamp(0, 1000);
            // PostgreSQL keeps eight extra significant digits in each
            // intermediate log, then rounds the quotient at the final scale.
            let sb = (scale + estimate - wb + 8).max(0);
            let sx = (scale + estimate - wx + 8).max(0);
            let denominator = ln_scaled(b, sb)?;
            if denominator == BigInt::ZERO {
                return Err(SqlError::new("22012", "division by zero"));
            }
            let mut numerator = ln_scaled(x, sx)?;
            if denominator.sign() == Sign::Minus {
                numerator = -numerator;
            }
            let shift = scale + sb - sx;
            numerator *= BigInt::from(ten(shift.max(0)));
            (
                rounded(numerator, denominator.magnitude() * ten((-shift).max(0))),
                scale,
            )
        } else {
            let scale = (16 - wx).max(i32::from(x.scale)).clamp(0, 1000);
            (ln_scaled(x, scale)?, scale)
        };
        input(&format!("{digits}e-{scale}"))
    }
}
