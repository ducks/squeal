use super::types::*;
use std::{cmp::Ordering, ffi::CString};

pub const MAX_DIMENSIONS: usize = 16_000;
const MAX_INPUT: usize = 1024 * 1024;

unsafe extern "C" {
    fn strtof_l(
        input: *const libc::c_char,
        end: *mut *mut libc::c_char,
        locale: libc::locale_t,
    ) -> libc::c_float;
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "Vec<u16>", into = "Vec<u16>")]
pub struct HalfVec(Vec<u16>);

impl TryFrom<Vec<u16>> for HalfVec {
    type Error = String;
    fn try_from(bits: Vec<u16>) -> std::result::Result<Self, String> {
        let value = Self(bits);
        if !value.valid() {
            return Err("invalid stored halfvec".into());
        }
        Ok(value)
    }
}
impl From<HalfVec> for Vec<u16> {
    fn from(value: HalfVec) -> Self {
        value.0
    }
}
impl PartialEq for HalfVec {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for HalfVec {}
impl PartialOrd for HalfVec {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for HalfVec {
    fn cmp(&self, other: &Self) -> Ordering {
        for (a, b) in self.0.iter().zip(&other.0) {
            let order = to_float(*a)
                .partial_cmp(&to_float(*b))
                .expect("stored halfvec values are finite");
            if order != Ordering::Equal {
                return order;
            }
        }
        self.0.len().cmp(&other.0.len())
    }
}

impl HalfVec {
    pub fn valid(&self) -> bool {
        (1..=MAX_DIMENSIONS).contains(&self.0.len())
            && self.0.iter().all(|bits| bits & 0x7c00 != 0x7c00)
    }
    pub fn dimensions(&self) -> usize {
        self.0.len()
    }
    pub fn check_dimensions(&self, expected: Option<u16>) -> Result<()> {
        if let Some(expected) = expected {
            if usize::from(expected) != self.0.len() {
                return Err(SqlError::new(
                    "22000",
                    format!("expected {expected} dimensions, not {}", self.0.len()),
                ));
            }
        }
        Ok(())
    }
    pub fn bytes(&self) -> usize {
        // Reserve the stored words and worst-case decimal rendering together.
        24 + self.0.len() * 18
    }
    pub fn output(&self) -> String {
        let mut text = String::with_capacity(self.0.len() * 10 + 2);
        text.push('[');
        for (index, bits) in self.0.iter().enumerate() {
            if index != 0 {
                text.push(',');
            }
            text.push_str(&shortest(to_float(*bits)));
        }
        text.push(']');
        text
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.0.len() * 2 + 4);
        bytes.extend_from_slice(&(self.0.len() as i16).to_be_bytes());
        bytes.extend_from_slice(&[0, 0]);
        for bits in &self.0 {
            bytes.extend_from_slice(&bits.to_be_bytes());
        }
        bytes
    }
}

fn check_dimension(dim: i32) -> Result<()> {
    if dim < 1 {
        return Err(SqlError::new(
            "22000",
            "halfvec must have at least 1 dimension",
        ));
    }
    if dim as usize > MAX_DIMENSIONS {
        return Err(SqlError::new(
            "54000",
            format!("halfvec cannot have more than {MAX_DIMENSIONS} dimensions"),
        ));
    }
    Ok(())
}
fn check_element(bits: u16) -> Result<()> {
    if bits & 0x7c00 == 0x7c00 {
        return Err(SqlError::new(
            "22000",
            if bits & 0x03ff == 0 {
                "infinite value not allowed in halfvec"
            } else {
                "NaN not allowed in halfvec"
            },
        ));
    }
    Ok(())
}
fn space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

struct NumericLocale(libc::locale_t);
impl NumericLocale {
    fn new() -> Result<Self> {
        let locale =
            unsafe { libc::newlocale(libc::LC_NUMERIC_MASK, c"C".as_ptr(), std::ptr::null_mut()) };
        if locale.is_null() {
            return Err(SqlError::new(
                "58000",
                "could not create numeric input locale",
            ));
        }
        Ok(Self(locale))
    }
}
impl Drop for NumericLocale {
    fn drop(&mut self) {
        unsafe { libc::freelocale(self.0) };
    }
}

pub fn input(original: &str) -> Result<HalfVec> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type halfvec: \"{original}\""),
        )
    };
    if original.len() > MAX_INPUT {
        return Err(SqlError::new(
            "54000",
            "halfvec input exceeds memory budget",
        ));
    }
    let text = CString::new(original).map_err(|_| invalid())?;
    let bytes = text.as_bytes_with_nul();
    let mut position = 0;
    while space(bytes[position]) {
        position += 1;
    }
    if bytes[position] != b'[' {
        return Err(invalid().detail("Vector contents must start with \"[\"."));
    }
    position += 1;
    while space(bytes[position]) {
        position += 1;
    }
    if bytes[position] == b']' {
        return Err(SqlError::new(
            "22000",
            "halfvec must have at least 1 dimension",
        ));
    }
    let locale = NumericLocale::new()?;
    let mut values = Vec::new();
    loop {
        if values.len() == MAX_DIMENSIONS {
            check_dimension(MAX_DIMENSIONS as i32 + 1)?;
        }
        while space(bytes[position]) {
            position += 1;
        }
        if bytes[position] == 0 {
            return Err(invalid());
        }
        // strtof_l reads the live, NUL-terminated buffer using a private C locale.
        // It reports an end pointer within that same buffer, without changing
        // the process or thread locale.
        let (value, consumed, errno) = unsafe {
            let start = text.as_ptr().add(position);
            let mut end = std::ptr::null_mut();
            *libc::__errno_location() = 0;
            let value = strtof_l(start, &mut end, locale.0);
            (
                value,
                end.offset_from(start) as usize,
                *libc::__errno_location(),
            )
        };
        if consumed == 0 {
            return Err(invalid());
        }
        let bits = from_float(value);
        if (errno == libc::ERANGE && value.is_infinite())
            || (bits & 0x7fff == 0x7c00 && !value.is_infinite())
        {
            return Err(SqlError::new(
                "22003",
                format!(
                    "\"{}\" is out of range for type halfvec",
                    &original[position..position + consumed]
                ),
            ));
        }
        check_element(bits)?;
        values.push(bits);
        position += consumed;
        while space(bytes[position]) {
            position += 1;
        }
        match bytes[position] {
            b',' => position += 1,
            b']' => {
                position += 1;
                break;
            }
            _ => return Err(invalid()),
        }
    }
    while space(bytes[position]) {
        position += 1;
    }
    if bytes[position] != 0 {
        return Err(invalid().detail("Junk after closing right brace."));
    }
    Ok(HalfVec(values))
}

#[cfg(test)]
pub fn decode(bytes: &[u8]) -> Result<HalfVec> {
    decode_with_modifier(bytes, None)
}

pub fn decode_with_modifier(bytes: &[u8], expected: Option<u16>) -> Result<HalfVec> {
    let insufficient = || SqlError::new("08P01", "insufficient data left in message");
    let header = bytes.get(..4).ok_or_else(insufficient)?;
    let dimensions = i16::from_be_bytes([header[0], header[1]]);
    let unused = i16::from_be_bytes([header[2], header[3]]);
    check_dimension(i32::from(dimensions))?;
    if let Some(expected) = expected {
        if i32::from(expected) != i32::from(dimensions) {
            return Err(SqlError::new(
                "22000",
                format!("expected {expected} dimensions, not {dimensions}"),
            ));
        }
    }
    if unused != 0 {
        return Err(SqlError::new(
            "22000",
            format!("expected unused to be 0, not {unused}"),
        ));
    }
    let mut values = Vec::with_capacity(dimensions as usize);
    for index in 0..dimensions as usize {
        let offset = 4 + index * 2;
        let value = bytes.get(offset..offset + 2).ok_or_else(insufficient)?;
        let bits = u16::from_be_bytes([value[0], value[1]]);
        check_element(bits)?;
        values.push(bits);
    }
    if bytes.len() != 4 + dimensions as usize * 2 {
        return Err(SqlError::new("22P03", "incorrect binary data format"));
    }
    Ok(HalfVec(values))
}

fn to_float(bits: u16) -> f32 {
    let magnitude = bits & 0x7fff;
    let exponent = magnitude >> 10;
    let mantissa = magnitude & 0x3ff;
    let value = if exponent == 0 {
        f32::from(mantissa) * (1.0 / 16_777_216.0)
    } else {
        f32::from_bits((u32::from(exponent) + 112) << 23 | u32::from(mantissa) << 13)
    };
    if bits & 0x8000 != 0 { -value } else { value }
}

fn from_float(value: f32) -> u16 {
    let raw = value.to_bits();
    let sign = ((raw >> 16) & 0x8000) as u16;
    let exponent = ((raw >> 23) & 0xff) as i32 - 127;
    let fraction = raw & 0x7fffff;
    if !value.is_finite() {
        return sign | if value.is_nan() { 0x7e00 } else { 0x7c00 };
    }
    if exponent > 15 {
        return sign | 0x7c00;
    }
    if exponent < -25 {
        return sign;
    }
    let shift = if exponent < -14 { -exponent - 1 } else { 13 } as u32;
    let significand = fraction | 0x800000;
    let mut rounded = significand >> shift;
    let remainder = significand & ((1 << shift) - 1);
    let halfway = 1 << (shift - 1);
    if remainder > halfway || (remainder == halfway && rounded & 1 != 0) {
        rounded += 1;
    }
    if exponent < -14 {
        sign | rounded as u16
    } else {
        sign | (((exponent + 14) as u32 * 1024 + rounded) as u16)
    }
}

fn shortest(value: f32) -> String {
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let positive = value.abs();
    let bits = positive.to_bits();
    let exact = f64::from(positive);
    let lower = (exact + f64::from(f32::from_bits(bits - 1))) / 2.0;
    let upper = (exact + f64::from(f32::from_bits(bits + 1))) / 2.0;
    // f64 represents f32 midpoints exactly. PostgreSQL excludes both endpoints
    // from shortest-decimal selection, even when ties-to-even would round back.
    let mut scientific = String::new();
    for precision in 0..9 {
        scientific = format!("{exact:.precision$e}");
        let candidate = scientific.parse::<f64>().expect("formatted decimal");
        if candidate > lower && candidate < upper {
            break;
        }
    }
    let (digits, exponent) = scientific.split_once('e').expect("scientific notation");
    let exponent = exponent.parse::<i32>().expect("decimal exponent");
    let digits = digits.replace('.', "");
    let digits = digits.trim_end_matches('0');
    let mut result = String::new();
    if value.is_sign_negative() {
        result.push('-');
    }
    if (-4..6).contains(&exponent) {
        let point = exponent + 1;
        if point <= 0 {
            result.push_str("0.");
            result.push_str(&"0".repeat((-point) as usize));
            result.push_str(digits);
        } else if point as usize >= digits.len() {
            result.push_str(digits);
            result.push_str(&"0".repeat(point as usize - digits.len()));
        } else {
            result.push_str(&digits[..point as usize]);
            result.push('.');
            result.push_str(&digits[point as usize..]);
        }
    } else {
        result.push_str(&digits[..1]);
        if digits.len() > 1 {
            result.push('.');
            result.push_str(&digits[1..]);
        }
        result.push('e');
        result.push(if exponent < 0 { '-' } else { '+' });
        if exponent.abs() < 10 {
            result.push('0');
        }
        result.push_str(&exponent.abs().to_string());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finite_half_roundtrips_and_order() {
        for bits in 0..=u16::MAX {
            if bits & 0x7c00 == 0x7c00 {
                continue;
            }
            assert_eq!(from_float(to_float(bits)), bits);
            let value = HalfVec(vec![bits]);
            assert_eq!(input(&value.output()).unwrap().0, value.0);
            assert_eq!(decode(&value.encode()).unwrap().0, value.0);
        }
        assert_eq!(input("[-0]").unwrap(), input("[0]").unwrap());
        assert!(input("[1,2]").unwrap() < input("[1,3]").unwrap());
        assert!(input("[1]").unwrap() < input("[1,0]").unwrap());
        assert!(input("[1,100]").unwrap() < input("[2]").unwrap());
    }

    #[test]
    fn rounding_syntax_and_limits() {
        assert_eq!(
            input(" [1.00048828125,1.00146484375,-0,0x1p-24,1e-100] ")
                .unwrap()
                .output(),
            "[1,1.0019531,-0,5.9604645e-08,0]"
        );
        assert_eq!(input("[65519]").unwrap().output(), "[65504]");
        assert_eq!(input("[65520]").unwrap_err().code, "22003");
        for text in ["[NaN]", "[nan(payload)]", "[Infinity]", "[-inf]", "[]"] {
            assert_eq!(input(text).unwrap_err().code, "22000", "{text}");
        }
        for text in ["", "1", "[", "[1,]", "[1 2]", "[1]junk", "[1,,2]", "[猫]"] {
            assert_eq!(input(text).unwrap_err().code, "22P02", "{text}");
        }
        let maximum = format!("[{}]", vec!["0"; MAX_DIMENSIONS].join(","));
        assert_eq!(input(&maximum).unwrap().dimensions(), MAX_DIMENSIONS);
        let excessive = format!("[{}]", vec!["0"; MAX_DIMENSIONS + 1].join(","));
        assert_eq!(input(&excessive).unwrap_err().code, "54000");
        assert_eq!(
            input("[1]")
                .unwrap()
                .check_dimensions(Some(2))
                .unwrap_err()
                .code,
            "22000"
        );
    }

    #[test]
    fn binary_and_stored_values_fail_closed() {
        for bits in [0x7c00, 0xfc00, 0x7c01, 0x7fff] {
            let mut bytes = vec![0, 1, 0, 0];
            bytes.extend_from_slice(&u16::to_be_bytes(bits));
            assert_eq!(decode(&bytes).unwrap_err().code, "22000");
            assert!(serde_json::from_str::<HalfVec>(&format!("[{bits}]")).is_err());
        }
        assert!(serde_json::from_str::<HalfVec>("[]").is_err());
        assert_eq!(decode(&[0, 1, 0]).unwrap_err().code, "08P01");
        assert_eq!(decode(&[0, 1, 0, 0]).unwrap_err().code, "08P01");
        assert_eq!(decode(&[0, 1, 0, 1, 0, 0]).unwrap_err().code, "22000");
        assert_eq!(decode(&[0, 1, 0, 0, 0, 0, 0]).unwrap_err().code, "22P03");
        assert_eq!(decode(&[0, 0, 0, 0]).unwrap_err().code, "22000");
    }
}
