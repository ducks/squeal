use super::types::*;
use std::{cmp::Ordering, ffi::CString};

mod output;

unsafe extern "C" {
    fn strtof_l(
        input: *const libc::c_char,
        end: *mut *mut libc::c_char,
        locale: libc::locale_t,
    ) -> libc::c_float;
}

// Store IEEE bits so JSON storage preserves infinities, NaN payloads and -0.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Float4(u32);
impl Float4 {
    pub fn from_bits(bits: u32) -> Self {
        Self(bits)
    }
    pub fn new(value: f32) -> Self {
        Self(value.to_bits())
    }
    pub fn bits(self) -> u32 {
        self.0
    }
    pub fn get(self) -> f32 {
        f32::from_bits(self.0)
    }
}
impl PartialEq for Float4 {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Float4 {}
impl PartialOrd for Float4 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Float4 {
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

pub fn input(original: &str) -> Result<Float4> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type real: \"{original}\""),
        )
    };
    let text = original.trim_start_matches(|c| matches!(c, ' ' | '\t'..='\r'));
    if text.is_empty() {
        return Err(invalid());
    }
    let input = CString::new(text).map_err(|_| invalid())?;
    // The locale is private to this call; strtof_l never changes process or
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
        let value = strtof_l(input.as_ptr(), &mut end, locale);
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
            format!("\"{}\" is out of range for type real", &text[..consumed]),
        ));
    }
    if (errno != 0 && errno != libc::ERANGE)
        || !text[consumed..]
            .chars()
            .all(|c| matches!(c, ' ' | '\t'..='\r'))
    {
        return Err(invalid());
    }
    Ok(Float4::new(value))
}

pub fn render(value: Float4, extra_float_digits: i8) -> String {
    if extra_float_digits > 0 {
        output::shortest(value.get())
    } else {
        legacy_output(value.get(), extra_float_digits)
    }
}

fn legacy_output(value: f32, extra_float_digits: i8) -> String {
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
    let precision = (6_i16 + extra_float_digits as i16).max(1) as usize;
    let scientific = format!("{:.*e}", precision - 1, f64::from(value.abs()));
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

pub fn narrow(value: f64) -> Result<Float4> {
    let result = value as f32;
    if result.is_infinite() && value.is_finite() {
        return Err(SqlError::new("22003", "value out of range: overflow"));
    }
    if result == 0.0 && value != 0.0 {
        return Err(SqlError::new("22003", "value out of range: underflow"));
    }
    Ok(Float4::new(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_and_serialization_preserve_ieee_bits() {
        assert_eq!(Float4::new(-0.0), Float4::new(0.0));
        assert_eq!(Float4::from_bits(0x7fc00001), Float4::from_bits(0xffc00002));
        assert!(Float4::new(f32::NAN) > Float4::new(f32::INFINITY));
        for bits in [0, 1, 0x80000000, 0x7f800000, 0x7fc00001, 0xffc00002] {
            let encoded = serde_json::to_string(&Float4::from_bits(bits)).unwrap();
            assert_eq!(
                serde_json::from_str::<Float4>(&encoded).unwrap().bits(),
                bits
            );
        }
        assert!(serde_json::from_str::<Float4>("4294967296").is_err());
    }

    #[test]
    fn range_and_output_boundaries() {
        for text in ["1e39", "-1e39", "1e-46", "-1e-46"] {
            assert_eq!(input(text).unwrap_err().code, "22003");
        }
        assert_eq!(input("1e-45").unwrap().bits(), 1);
        assert_eq!(render(Float4::from_bits(1), 1), "1e-45");
        assert_eq!(render(Float4::new(-0.0), 1), "-0");
        assert_eq!(render(Float4::new(1e6), 1), "1e+06");
        assert_eq!(render(Float4::new(f32::MAX), 1), "3.4028235e+38");
        assert_eq!(narrow(1e39).unwrap_err().code, "22003");
        assert_eq!(narrow(1e-46).unwrap_err().code, "22003");
        assert!(narrow(f64::INFINITY).unwrap().get().is_infinite());
        assert!(narrow(f64::NAN).unwrap().get().is_nan());
    }
}
