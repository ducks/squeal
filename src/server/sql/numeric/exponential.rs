// Decimal exponential for numeric exp and fractional powers.
use super::*;
use num_bigint::{BigInt, BigUint, Sign};

// PostgreSQL 18.7 numeric_exp rounds log10(e) to 15 decimal places.
// The full constant gives a different display scale at 2.302585092994045.
#[allow(clippy::approx_constant)]
pub(super) const PG_LOG10_E: f64 = 0.434_294_481_903_252;

impl Numeric {
    pub(in crate::sql) fn exponential(&self) -> Result<Self> {
        let Finite(n) = &self.0 else {
            return match self.0 {
                NegativeInfinity => input("0"),
                _ => Ok(self.clone()),
            };
        };
        // Match numeric_exp's weight estimate, including truncation toward zero.
        // Floating point selects the display scale only.
        let val = self.output().parse::<f64>().expect("valid decimal");
        let weight = (val * PG_LOG10_E).clamp(-2000., 2000.) as i32;
        let scale = (16 - weight).max(i32::from(n.scale)).clamp(0, 1000);
        if val >= 6000. {
            return Err(numeric_overflow());
        }
        if val <= -6000. {
            return input(&format!("0e-{scale}"));
        }
        let coefficient = if n.digits.is_empty() {
            BigInt::ZERO
        } else {
            let sign = if n.negative { Sign::Minus } else { Sign::Plus };
            let digits = BigUint::parse_bytes(n.digits.as_bytes(), 10).expect("decimal digits");
            BigInt::from_biguint(sign, digits)
        };
        exp_scaled(&coefficient, n.digits.len() as i32 - n.point, scale)
    }
}

// x denotes a signed coefficient times 10^(-input_scale).
pub(super) fn exp_scaled(x: &BigInt, input_scale: i32, output_scale: i32) -> Result<Numeric> {
    if !(-8192..=i32::from(MAX_SCALE)).contains(&input_scale) || !(0..=1000).contains(&output_scale)
    {
        return Err(SqlError::new(
            "54000",
            "exponential precision limit exceeded",
        ));
    }
    let estimate = format!("{x}e{}", -input_scale)
        .parse::<f64>()
        .expect("scaled integer");
    // PostgreSQL 18.7 exp_var applies this guard to the float8 approximation.
    if estimate >= 6000. {
        return Err(SqlError::new("22003", "value overflows numeric format"));
    }
    if estimate <= -6000. {
        return input(&format!("0e-{output_scale}"));
    }

    // Use four bits per required decimal digit and 64 extra guard bits.
    // Only positive exponents need extra integer places before rounding.
    let integer_places = (estimate.max(0.) * std::f64::consts::LOG10_E) as usize + 1;
    let bits = 4 * (integer_places + output_scale as usize) + 64;
    let unit = BigUint::from(1u32) << bits;
    let ten = |power: i32| BigUint::from(10u32).pow(power as u32);
    let numerator = x.magnitude() * ten((-input_scale).max(0));
    let mut denominator = ten(input_scale.max(0));

    // Divide by powers of two until |x|/2^k <= 1/32. At most 18
    // squarings restore the original exponent after summing the series.
    let mut k = 0;
    let limit = &numerator << 5;
    while denominator < limit {
        denominator <<= 1;
        k += 1;
    }
    let reduced = (numerator << bits) / denominator;
    let mut sum = unit.clone();
    let mut term = unit.clone();
    for i in 1u32.. {
        term = ((term * &reduced) >> bits) / i;
        if term == BigUint::ZERO {
            break;
        }
        sum += &term;
    }
    for _ in 0..k {
        sum = (&sum * &sum) >> bits;
    }

    // Reciprocal for negative arguments avoids alternating cancellation.
    // Round the final quotient once, with ties away from zero.
    let scale = ten(output_scale);
    let rounded = if x.sign() == Sign::Minus {
        (scale * unit + (&sum >> 1)) / sum
    } else {
        (scale * sum + (&unit >> 1)) >> bits
    };
    input(&format!("{rounded}e-{output_scale}"))
}
