use super::types::*;
use std::{cmp::Ordering, ffi::CString};

pub(super) mod output;

unsafe extern "C" {
    fn strtod_l(
        input: *const libc::c_char,
        end: *mut *mut libc::c_char,
        locale: libc::locale_t,
    ) -> libc::c_double;
}

// Store IEEE bits so JSON storage preserves infinities, NaN payloads and -0.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Float8(u64);
impl Float8 {
    pub(super) fn power(self, exponent: Self) -> Result<Self> {
        let (x, y) = (self.get(), exponent.get());
        if x == 0.0 && y < 0.0 {
            return Err(SqlError::new(
                "2201F",
                "zero raised to a negative power is undefined",
            ));
        }
        if x < 0.0 && y.is_finite() && y.floor() != y {
            return Err(SqlError::new(
                "2201F",
                "a negative number raised to a non-integer power yields a complex result",
            ));
        }
        let value = x.powf(y);
        if x.is_finite() && y.is_finite() {
            if value.is_infinite() {
                return Err(SqlError::new("22003", "value out of range: overflow"));
            }
            if value == 0.0 && x != 0.0 {
                return Err(SqlError::new("22003", "value out of range: underflow"));
            }
        }
        Ok(Self::new(value))
    }

    pub(super) fn subtract(self, other: Self) -> Result<Self> {
        let (x, y) = (self.get(), other.get());
        let value = x - y;
        if value.is_infinite() && x.is_finite() && y.is_finite() {
            return Err(SqlError::new("22003", "value out of range: overflow"));
        }
        Ok(Self::new(value))
    }

    pub fn from_bits(bits: u64) -> Self {
        Self(bits)
    }
    pub fn new(value: f64) -> Self {
        Self(value.to_bits())
    }
    pub fn bits(self) -> u64 {
        self.0
    }
    pub fn get(self) -> f64 {
        f64::from_bits(self.0)
    }
}
impl PartialEq for Float8 {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Float8 {}
impl PartialOrd for Float8 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Float8 {
    fn cmp(&self, other: &Self) -> Ordering {
        let (a, b) = (self.get(), other.get());
        match (a.is_nan(), b.is_nan()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => a.partial_cmp(&b).expect("non-NaN values are ordered"),
        }
    }
}

pub fn input(original: &str) -> Result<Float8> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type double precision: \"{original}\""),
        )
    };
    let text = original.trim_start_matches(|c| matches!(c, ' ' | '\t'..='\r'));
    if text.is_empty() {
        return Err(invalid());
    }
    let input = CString::new(text).map_err(|_| invalid())?;
    // The locale is private to this call; strtod_l never changes process or
    // thread locale, and the end pointer stays inside the live CString.
    let (value, consumed, errno) = unsafe {
        let locale = libc::newlocale(libc::LC_NUMERIC_MASK, c"C".as_ptr(), std::ptr::null_mut());
        if locale.is_null() {
            return Err(SqlError::new(
                "58000",
                "could not create numeric input locale",
            ));
        }
        let mut end = std::ptr::null_mut();
        *libc::__errno_location() = 0;
        let value = strtod_l(input.as_ptr(), &mut end, locale);
        let errno = *libc::__errno_location();
        let consumed = end.offset_from(input.as_ptr()) as usize;
        libc::freelocale(locale);
        (value, consumed, errno)
    };
    if consumed == 0 {
        return Err(invalid());
    }
    if errno == libc::ERANGE && (value == 0.0 || value.is_infinite()) {
        return Err(SqlError::new(
            "22003",
            format!(
                "\"{}\" is out of range for type double precision",
                &text[..consumed]
            ),
        ));
    }
    if (errno != 0 && errno != libc::ERANGE)
        || !text[consumed..]
            .chars()
            .all(|c| matches!(c, ' ' | '\t'..='\r'))
    {
        return Err(invalid());
    }
    Ok(Float8::new(value))
}

pub fn render(value: Float8, extra_float_digits: i8) -> String {
    if extra_float_digits > 0 {
        output::shortest(value.get())
    } else {
        legacy_output(value.get(), extra_float_digits)
    }
}

fn legacy_output(value: f64, extra_float_digits: i8) -> String {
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
    let precision = (15_i16 + extra_float_digits as i16).max(1) as usize;
    let scientific = format!("{:.*e}", precision - 1, value.abs());
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("scientific formatter exponent");
    let exponent: i32 = exponent
        .parse()
        .expect("scientific formatter integer exponent");
    let digits = mantissa.replace('.', "");
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let mut result = if exponent < -4 || exponent >= precision as i32 {
        let mut mantissa = digits[..1].to_owned();
        if digits.len() > 1 {
            mantissa.push('.');
            mantissa.push_str(&digits[1..]);
        }
        format!("{mantissa}e{exponent:+03}")
    } else {
        let point = exponent + 1;
        if point <= 0 {
            format!("0.{}{digits}", "0".repeat((-point) as usize))
        } else if point as usize >= digits.len() {
            format!("{digits}{}", "0".repeat(point as usize - digits.len()))
        } else {
            let (a, b) = digits.split_at(point as usize);
            format!("{a}.{b}")
        }
    };
    if value.is_sign_negative() {
        result.insert(0, '-');
    }
    result
}

pub fn integer(value: Float8, target: Type) -> Result<i64> {
    let rounded = value.get().round_ties_even();
    let (bound, name) = match target {
        Type::Int2 => (32768.0, "smallint"),
        Type::Int4 => (2147483648.0, "integer"),
        Type::Int8 => (9223372036854775808.0, "bigint"),
        _ => {
            return Err(SqlError::new(
                "XX000",
                "invalid floating-point integer cast",
            ));
        }
    };
    if !(-bound..bound).contains(&rounded) {
        return Err(SqlError::new("22003", format!("{name} out of range")));
    }
    Ok(rounded as i64)
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source_name = source.display_name();
    let target_name = target.display_name();
    let source = if source == Type::Float4 {
        Type::Float8
    } else {
        source.string_cast_type()
    };
    let target = if target == Type::Float4 {
        Type::Float8
    } else {
        target.string_cast_type()
    };
    if source != Type::Float8 && target != Type::Float8 {
        return Ok(());
    }
    if matches!(
        (source, target),
        (
            Type::Float8,
            Type::Float8
                | Type::Numeric
                | Type::Text
                | Type::Name
                | Type::Int2
                | Type::Int4
                | Type::Int8
        ) | (
            Type::Unknown
                | Type::Numeric
                | Type::Text
                | Type::Name
                | Type::Int2
                | Type::Int4
                | Type::Int8,
            Type::Float8
        )
    ) {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!("cannot cast type {} to {}", source_name, target_name),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_ordering_keeps_nan_above_infinity_and_zeros_equal() {
        let positive_nan = Float8::from_bits(0x7ff8000000000001);
        let negative_nan = Float8::from_bits(0xfff8000000000042);
        assert_eq!(positive_nan, negative_nan);
        assert!(positive_nan > Float8::new(f64::INFINITY));
        assert_eq!(Float8::new(-0.0), Float8::new(0.0));
        for bits in [
            0x8000000000000000,
            0x7ff8000000000001,
            0xfff8000000000042,
            1,
        ] {
            let value = Float8::from_bits(bits);
            let encoded = serde_json::to_string(&value).unwrap();
            let decoded: Float8 = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded.bits(), bits);
        }
    }

    #[test]
    fn integer_cast_rounds_ties_before_checking_bounds() {
        for (value, expected) in [
            (2.5, 2),
            (3.5, 4),
            (-2.5, -2),
            (-3.5, -4),
            (-32768.5, -32768),
        ] {
            assert_eq!(integer(Float8::new(value), Type::Int2).unwrap(), expected);
        }
        for value in [32767.5, -32768.6, f64::NAN, f64::INFINITY] {
            assert_eq!(
                integer(Float8::new(value), Type::Int2).unwrap_err().code,
                "22003"
            );
        }
        assert_eq!(legacy_output(-0.0, 0), "-0");
        assert_eq!(legacy_output(f64::from_bits(1), 0), "4.94065645841247e-324");
    }
}
