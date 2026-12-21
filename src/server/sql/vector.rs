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
#[serde(try_from = "Vec<u32>", into = "Vec<u32>")]
pub struct DenseVector(Vec<u32>);

impl TryFrom<Vec<u32>> for DenseVector {
    type Error = String;
    fn try_from(bits: Vec<u32>) -> std::result::Result<Self, String> {
        let value = Self(bits);
        if !value.valid() {
            return Err("invalid stored vector".into());
        }
        Ok(value)
    }
}
impl From<DenseVector> for Vec<u32> {
    fn from(value: DenseVector) -> Self {
        value.0
    }
}
impl PartialEq for DenseVector {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for DenseVector {}
impl PartialOrd for DenseVector {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for DenseVector {
    fn cmp(&self, other: &Self) -> Ordering {
        for (a, b) in self.0.iter().zip(&other.0) {
            let order = f32::from_bits(*a)
                .partial_cmp(&f32::from_bits(*b))
                .expect("stored vector values are finite");
            if order != Ordering::Equal {
                return order;
            }
        }
        self.0.len().cmp(&other.0.len())
    }
}

impl DenseVector {
    pub fn valid(&self) -> bool {
        (1..=MAX_DIMENSIONS).contains(&self.0.len())
            && self.0.iter().all(|bits| f32::from_bits(*bits).is_finite())
    }
    pub fn dimensions(&self) -> usize {
        self.0.len()
    }
    pub fn check_dimensions(&self, expected: Option<u16>) -> Result<()> {
        if let Some(expected) = expected {
            if usize::from(expected) != self.dimensions() {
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
        24 + self.0.len() * 24
    }
    pub fn output(&self) -> String {
        let mut text = String::with_capacity(self.0.len() * 10 + 2);
        text.push('[');
        for (index, bits) in self.0.iter().enumerate() {
            if index != 0 {
                text.push(',');
            }
            text.push_str(&super::float4::render(
                super::float4::Float4::from_bits(*bits),
                1,
            ));
        }
        text.push(']');
        text
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.0.len() * 4 + 4);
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
            "vector must have at least 1 dimension",
        ));
    }
    if dim as usize > MAX_DIMENSIONS {
        return Err(SqlError::new(
            "54000",
            format!("vector cannot have more than {MAX_DIMENSIONS} dimensions"),
        ));
    }
    Ok(())
}
fn check_element(bits: u32) -> Result<()> {
    if !f32::from_bits(bits).is_finite() {
        return Err(SqlError::new(
            "22000",
            if f32::from_bits(bits).is_infinite() {
                "infinite value not allowed in vector"
            } else {
                "NaN not allowed in vector"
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

pub fn input(original: &str) -> Result<DenseVector> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type vector: \"{original}\""),
        )
    };
    if original.len() > MAX_INPUT {
        return Err(SqlError::new("54000", "vector input exceeds memory budget"));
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
            "vector must have at least 1 dimension",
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
        let bits = value.to_bits();
        if errno == libc::ERANGE && value.is_infinite() {
            return Err(SqlError::new(
                "22003",
                format!(
                    "\"{}\" is out of range for type vector",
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
    Ok(DenseVector(values))
}

#[cfg(test)]
pub fn decode(bytes: &[u8]) -> Result<DenseVector> {
    decode_with_modifier(bytes, None)
}

pub fn decode_with_modifier(bytes: &[u8], expected: Option<u16>) -> Result<DenseVector> {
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
        let offset = 4 + index * 4;
        let value = bytes.get(offset..offset + 4).ok_or_else(insufficient)?;
        let bits = u32::from_be_bytes([value[0], value[1], value[2], value[3]]);
        check_element(bits)?;
        values.push(bits);
    }
    if bytes.len() != 4 + dimensions as usize * 4 {
        return Err(SqlError::new("22P03", "incorrect binary data format"));
    }
    Ok(DenseVector(values))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_ordering_and_storage_bits() {
        let negative = input("[-0]").unwrap();
        let positive = input("[0]").unwrap();
        assert_eq!(negative, positive);
        assert_ne!(negative.encode(), positive.encode());
        let restored: DenseVector =
            serde_json::from_slice(&serde_json::to_vec(&negative).unwrap()).unwrap();
        assert_eq!(restored.encode(), negative.encode());
        assert_eq!(input("[1e-9999,-1e-9999]").unwrap().output(), "[0,-0]");
        assert!(input("[1,2]").unwrap() < input("[1,2,0]").unwrap());
        let maximum = input(&format!("[{}]", vec!["0"; MAX_DIMENSIONS].join(","))).unwrap();
        assert_eq!(maximum.dimensions(), MAX_DIMENSIONS);
        assert!(maximum.bytes() >= maximum.encode().len() + maximum.output().len());
        assert_eq!(decode(&maximum.encode()).unwrap(), maximum);
        assert_eq!(maximum.check_dimensions(Some(1)).unwrap_err().code, "22000");
        maximum.check_dimensions(Some(16000)).unwrap();
        assert_eq!(
            input(&format!("[{}]", vec!["0"; MAX_DIMENSIONS + 1].join(",")))
                .unwrap_err()
                .code,
            "54000"
        );
        assert_eq!(input(&" ".repeat(MAX_INPUT + 1)).unwrap_err().code, "54000");
        assert!(input("[1\0]").is_err());
        for raw in [
            "[]",
            "[2139095040]",
            "[4286578688]",
            "[2143289344]",
            "[-1]",
            "[4294967296]",
        ] {
            assert!(serde_json::from_str::<DenseVector>(raw).is_err(), "{raw}");
        }
        assert!(DenseVector::try_from(vec![0; MAX_DIMENSIONS + 1]).is_err());
        assert_eq!(
            decode_with_modifier(&input("[1,2]").unwrap().encode(), Some(3))
                .unwrap_err()
                .code,
            "22000"
        );
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
    fn unhex(text: &str) -> Vec<u8> {
        text.as_bytes()
            .chunks_exact(2)
            .map(|s| u8::from_str_radix(std::str::from_utf8(s).unwrap(), 16).unwrap())
            .collect()
    }

    #[test]
    #[ignore = "requires live pgvector observations"]
    fn postgres_vector_primitives_contract() {
        let path = std::env::var("SQUEAL_VECTOR_REFERENCE").unwrap();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let texts = data["text"].as_array().unwrap();
        let binary = data["binary"].as_array().unwrap();
        assert_eq!(texts.len(), 430);
        assert_eq!(binary.len(), 1024);
        for case in texts {
            let source = case["input"].as_str().unwrap();
            match input(source) {
                Ok(value) => {
                    assert!(case["error"].is_null(), "{case}");
                    assert_eq!(
                        value.output(),
                        case["result"][0][0].as_str().unwrap(),
                        "{source}"
                    );
                    assert_eq!(
                        hex(&value.encode()),
                        case["result"][0][1].as_str().unwrap(),
                        "{source}"
                    );
                }
                Err(error) => {
                    assert_eq!(error.code, case["error"]["C"].as_str().unwrap(), "{source}");
                    assert_eq!(
                        error.message,
                        case["error"]["M"].as_str().unwrap(),
                        "{source}"
                    );
                    assert_eq!(
                        error.detail.as_deref(),
                        case["error"]["D"].as_str(),
                        "{source}"
                    );
                }
            }
        }
        for case in binary {
            let bytes = unhex(case["input_hex"].as_str().unwrap());
            match decode(&bytes) {
                Ok(value) => {
                    assert!(case["error"].is_null(), "{case}");
                    assert_eq!(
                        hex(value.output().as_bytes()),
                        case["result"][0][0].as_str().unwrap()
                    );
                    assert_eq!(hex(&value.encode()), case["result"][0][1].as_str().unwrap());
                }
                Err(error) => {
                    assert_eq!(error.code, case["error"]["C"].as_str().unwrap(), "{case}")
                }
            }
        }
        for case in data["ordering"].as_array().unwrap() {
            let a = input(case["left"].as_str().unwrap()).unwrap();
            let b = input(case["right"].as_str().unwrap()).unwrap();
            assert_eq!(a < b, case["result"][0] == "t");
            assert_eq!(a == b, case["result"][1] == "t");
        }
    }
}
