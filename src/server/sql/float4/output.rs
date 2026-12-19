//! PostgreSQL 18.7 float4 midpoint-excluding conversion and decimal layout.
//! The arithmetic is adapted from ryu 1.0.23, under LICENSE-BOOST in the sibling float8
//! directory. PostgreSQL's common/f2s.c supplies the interval and layout rules.

use super::super::float8::output::{common, d2s_full_table};
#[path = "f2s.rs"]
mod f2s;
#[path = "f2s_intrinsics.rs"]
mod f2s_intrinsics;

pub fn shortest(value: f32) -> String {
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
    let mantissa = bits & ((1_u32 << 23) - 1);
    let exponent = (bits >> 23) & 0xff;
    let e2 = exponent as i32 - 127 - 23;
    let mut decimal = if (-23..=0).contains(&e2) && mantissa & ((1_u32 << -e2) - 1) == 0 {
        f2s::FloatingDecimal32 {
            mantissa: ((1_u32 << 23) | mantissa) >> -e2,
            exponent: 0,
        }
    } else {
        f2s::f2d(mantissa, exponent)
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
    if (-4..6).contains(&exp) {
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
