// Use the pinned numeric.c scale estimates, preserving decimal arithmetic
// for the calculation itself.
use super::*;
use num_bigint::{BigInt, BigUint};

fn ten(n: i32) -> BigUint {
    debug_assert!(n >= 0);
    BigUint::from(10u8).pow(n as u32)
}

fn overflow() -> SqlError {
    SqlError::new("22003", "value overflows numeric format")
}

fn scale(x: &Number, y: &Number, weight: i32) -> i32 {
    (16 - weight)
        .max(i32::from(x.scale.max(y.scale)))
        .clamp(0, 1000)
}

fn integral(x: &Number, y: &Number, exponent: i32) -> Result<Numeric> {
    // Estimate the decimal weight from up to four leading base-10000 groups.
    let width = ((x.point - 1).rem_euclid(4) + 13) as usize;
    let len = x.digits.len().min(width);
    let head = x.digits[..len].parse::<f64>().expect("decimal digits");
    let estimate = f64::from(exponent) * (head.log10() + f64::from(x.point - len as i32));
    if estimate > 131072.0 {
        return Err(overflow());
    }
    if estimate < -1001.0 {
        return Numeric::from_coefficient(BigUint::ZERO, false, 1000);
    }
    let weight = estimate as i32;
    let output = scale(x, y, weight);
    let negative = x.negative && exponent & 1 != 0;
    // Integral powers of ten only change the decimal point. Avoid building
    // a large fixed-point unit and squaring all its implied zeros.
    if x.digits == "1" {
        if weight >= MAX_BEFORE_DECIMAL {
            return Err(overflow());
        }
        if weight + output < 0 {
            return Numeric::from_coefficient(BigUint::ZERO, false, output as u16);
        }
        return Ok(Numeric(Finite(Number {
            digits: "1".into(),
            point: weight + 1,
            negative,
            scale: output as u16,
        })));
    }
    let mut n = exponent.unsigned_abs();
    // Retain the exact input and guard digits for squaring. For reciprocals
    // of very small products both the leading zeros and the whole digits
    // of the final quotient need room in the working scale.
    let work = (output
        + 32
        + if exponent < 0 {
            2 * weight.max(0)
        } else {
            weight.max(0)
        })
    .max(i32::from(x.scale));
    check_work((work + x.point.max(weight).max(0)) as usize)?;
    let unit = ten(work);
    let mut factor = BigUint::parse_bytes(x.digits.as_bytes(), 10).expect("decimal digits")
        * ten(work + x.point - x.digits.len() as i32);
    let mut result = unit.clone();
    let round = |v: BigUint| (v + (&unit >> 1usize)) / &unit;
    while n > 0 {
        if n & 1 != 0 {
            result = round(result * &factor);
        }
        n >>= 1;
        if n != 0 {
            factor = round(&factor * &factor);
        }
    }
    let (numerator, denominator) = if exponent < 0 {
        if result == BigUint::ZERO {
            return Err(overflow());
        }
        (ten(work + output), result)
    } else {
        (result, ten(work - output))
    };
    let magnitude = (numerator + (&denominator >> 1usize)) / denominator;
    Numeric::from_coefficient(magnitude, negative, output as u16)
}

// Multiply ln(abs(x)) by y and round back to the same scale. Keeping the
// coefficient separate avoids expanding intermediate values into SQL text.
fn log_product(x: &Number, y: &Number, precision: i32) -> Result<BigInt> {
    check_work(y.digits.len().max(y.point.max(0) as usize))?;
    let ln = logarithm::ln_scaled(x, precision)?;
    let digits = BigInt::parse_bytes(y.digits.as_bytes(), 10).expect("decimal digits");
    let shift = y.point - y.digits.len() as i32;
    let product = ln * if y.negative { -digits } else { digits };
    Ok(if shift < 0 {
        logarithm::rounded(product, ten(-shift))
    } else {
        product * BigInt::from(ten(shift))
    })
}

fn general(x: &Number, y: &Number) -> Result<Numeric> {
    let w = logarithm::weight(x);
    let low = (8 - w).max(0);
    let first = log_product(x, y, low)?;
    let estimate = format!("{first}e-{low}")
        .parse::<f64>()
        .expect("signed decimal");
    if estimate > 6020.0 {
        return Err(overflow());
    }
    if estimate < -6020.0 {
        return Numeric::from_coefficient(BigUint::ZERO, false, 1000);
    }
    let weight = (estimate * exponential::PG_LOG10_E) as i32;
    let output = scale(x, y, weight);
    let precision = ((output + weight).max(0) - w + 8).max(0);
    let product = log_product(x, y, precision)?;
    let result = exponential::exp_scaled(&product, precision, output)?;
    let odd =
        y.point == y.digits.len() as i32 && y.digits.as_bytes().last().is_some_and(|d| d & 1 != 0);
    Ok(if x.negative && odd {
        result.negate()
    } else {
        result
    })
}

impl Numeric {
    pub(in crate::sql) fn power(&self, exponent: &Self) -> Result<Self> {
        let (Finite(x), Finite(y)) = (&self.0, &exponent.0) else {
            return self.special_power(exponent);
        };
        if self.zero() && y.negative {
            return Err(SqlError::new(
                "2201F",
                "zero raised to a negative power is undefined",
            ));
        }
        let integer = y.point >= y.digits.len() as i32;
        if x.negative && !integer {
            return Err(SqlError::new(
                "2201F",
                "a negative number raised to a non-integer power yields a complex result",
            ));
        }
        let small = if integer {
            exponent.integer(Type::Int4).ok()
        } else {
            None
        };
        if self.zero() || exponent.zero() {
            let s = if small.is_some() { scale(x, y, 0) } else { 16 };
            let value = if exponent.zero() {
                ten(s)
            } else {
                BigUint::ZERO
            };
            return Self::from_coefficient(value, false, s as u16);
        }
        match small {
            Some(n) => integral(x, y, n as i32),
            None => general(x, y),
        }
    }
}
