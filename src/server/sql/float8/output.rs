//! PostgreSQL 18.7's midpoint-excluding Ryu conversion and decimal layout.
//! The arithmetic is adapted from ryu 1.0.23, under LICENSE-BOOST in this
//! directory. PostgreSQL's common/d2s.c supplies the interval and layout rules.

#[path = "common.rs"]
pub(in crate::sql) mod common;
#[path = "d2s.rs"]
mod d2s;
#[path = "d2s_full_table.rs"]
pub(in crate::sql) mod d2s_full_table;
#[path = "d2s_intrinsics.rs"]
mod d2s_intrinsics;

pub fn shortest(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-Infinity"
        } else {
            "Infinity"
        }
        .into();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let bits = value.to_bits();
    let mantissa = bits & ((1_u64 << 52) - 1);
    let exponent = ((bits >> 52) & 0x7ff) as u32;
    let e2 = exponent as i32 - 1023 - 52;
    let mut decimal = if (-52..=0).contains(&e2) && mantissa & ((1_u64 << -e2) - 1) == 0 {
        d2s::FloatingDecimal64 {
            mantissa: ((1_u64 << 52) | mantissa) >> -e2,
            exponent: 0,
        }
    } else {
        d2s::d2d(mantissa, exponent)
    };
    while decimal.mantissa % 10 == 0 {
        decimal.mantissa /= 10;
        decimal.exponent += 1;
    }
    let digits = decimal.mantissa.to_string();
    let exp = decimal.exponent + digits.len() as i32 - 1;
    let mut out = String::with_capacity(25);
    if value.is_sign_negative() {
        out.push('-');
    }
    if (-4..15).contains(&exp) {
        let point = exp + 1;
        if point <= 0 {
            out.push_str("0.");
            for _ in 0..-point {
                out.push('0');
            }
            out.push_str(&digits);
        } else if point as usize >= digits.len() {
            out.push_str(&digits);
            for _ in digits.len()..point as usize {
                out.push('0');
            }
        } else {
            out.push_str(&digits[..point as usize]);
            out.push('.');
            out.push_str(&digits[point as usize..]);
        }
    } else {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if exp < 0 { '-' } else { '+' });
        if exp.abs() < 10 {
            out.push('0');
        }
        out.push_str(&exp.abs().to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::shortest;

    #[test]
    fn postgres_midpoints_and_layout() {
        for (bits, expected) in [
            (0x4350000000000002, "1.8014398509481992e+16"),
            (0x3e60000000000000, "2.9802322387695312e-08"),
            (0x0000000000000001, "5e-324"),
            (0x7fefffffffffffff, "1.7976931348623157e+308"),
            (0x8000000000000000, "-0"),
            (0x7ff8000000000001, "NaN"),
        ] {
            assert_eq!(shortest(f64::from_bits(bits)), expected);
        }
        assert_eq!(shortest(0.0001), "0.0001");
        assert_eq!(shortest(0.00001), "1e-05");
        assert_eq!(shortest(1e14), "100000000000000");
        assert_eq!(shortest(1e15), "1e+15");
    }
}
