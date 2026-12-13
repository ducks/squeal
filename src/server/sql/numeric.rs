use super::{decimal::Number, types::*};
use std::cmp::Ordering;

// Keep input and expanded decimal storage bounded independently of wire limits.
const MAX_DECIMAL: usize = 4096;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Numeric(Number);

impl TryFrom<String> for Numeric {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        input(&value).map_err(|error| error.message)
    }
}
impl From<Numeric> for String {
    fn from(value: Numeric) -> Self {
        value.output()
    }
}
impl PartialEq for Numeric {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Numeric {}
impl PartialOrd for Numeric {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Numeric {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.compare(&other.0)
    }
}

pub fn input(original: &str) -> Result<Numeric> {
    if original.len() > MAX_DECIMAL {
        return Err(SqlError::new("54000", "numeric input limit exceeded"));
    }
    let text = original.trim_matches(|c| matches!(c, ' ' | '\t'..='\r'));
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if matches!(
        unsigned.to_ascii_lowercase().as_str(),
        "nan" | "infinity" | "inf"
    ) {
        return Err(SqlError::new(
            "0A000",
            "nonfinite numeric values are not supported",
        ));
    }
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type numeric: \"{original}\""),
        )
    };
    let bytes = unsigned.as_bytes();
    let mut i = 0;
    let mut digits = 0;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
        digits += 1;
    }
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return Err(invalid());
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return Err(invalid());
        }
    }
    if i != bytes.len() {
        return Err(invalid());
    }
    let number = Number::input(text.strip_prefix('+').unwrap_or(text))?;
    if number.rendered_len() > MAX_DECIMAL {
        return Err(SqlError::new("54000", "expanded numeric limit exceeded"));
    }
    Ok(Numeric(number))
}

impl Numeric {
    pub fn output(&self) -> String {
        let mut out = String::with_capacity(self.0.rendered_len());
        self.0.write(&mut out);
        out
    }
    pub fn valid(&self) -> bool {
        self.0.valid() && self.0.rendered_len() <= MAX_DECIMAL
    }
    pub fn bytes(&self) -> usize {
        self.0.digits.len() + self.0.rendered_len() + 48
    }
    pub fn negate(mut self) -> Self {
        if !self.0.digits.is_empty() {
            self.0.negative = !self.0.negative;
        }
        self
    }
    fn integer(&self, target: Type) -> Result<i64> {
        let n = &self.0;
        let range = || SqlError::new("22003", format!("{} out of range", target.display_name()));
        if n.point > 19 {
            return Err(range());
        }
        let mut magnitude = 0u64;
        for i in 0..n.point.max(0) as usize {
            magnitude = magnitude * 10
                + u64::from(n.digits.as_bytes().get(i).copied().unwrap_or(b'0') - b'0');
        }
        // Numeric rounds ties away from zero, unlike float8's ties-to-even cast.
        if n.point >= 0
            && n.digits
                .as_bytes()
                .get(n.point as usize)
                .is_some_and(|d| *d >= b'5')
        {
            magnitude += 1;
        }
        let signed = if n.negative {
            -(magnitude as i128)
        } else {
            magnitude as i128
        };
        let value = i64::try_from(signed).map_err(|_| range())?;
        if target == Type::Int2 && i16::try_from(value).is_err()
            || target == Type::Int4 && i32::try_from(value).is_err()
        {
            return Err(range());
        }
        Ok(value)
    }
    pub fn binary(&self) -> Vec<u8> {
        let n = &self.0;
        let weight = if n.digits.is_empty() {
            0
        } else {
            (n.point - 1).div_euclid(4)
        };
        let mut groups = Vec::<u16>::new();
        if !n.digits.is_empty() {
            let last = (n.point - n.digits.len() as i32).div_euclid(4);
            for group in (last..=weight).rev() {
                let mut value = 0;
                for place in (0..4).rev() {
                    let index = n.point - 1 - (group * 4 + place);
                    let digit = if index < 0 {
                        0
                    } else {
                        n.digits
                            .as_bytes()
                            .get(index as usize)
                            .map_or(0, |d| d - b'0')
                    };
                    value = value * 10 + u16::from(digit);
                }
                groups.push(value);
            }
        }
        let mut out = Vec::new();
        for value in [
            groups.len() as u16,
            weight as i16 as u16,
            if n.negative { 0x4000 } else { 0 },
            n.scale,
        ] {
            out.extend_from_slice(&value.to_be_bytes());
        }
        for group in groups {
            out.extend_from_slice(&group.to_be_bytes());
        }
        out
    }
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if source != Type::Numeric && target != Type::Numeric {
        return Ok(());
    }
    if source == Type::Float8 && target == Type::Numeric {
        return Err(SqlError::new(
            "0A000",
            "float8 to numeric casts are not supported",
        ));
    }
    if matches!(
        (source, target),
        (
            Type::Numeric,
            Type::Numeric
                | Type::Float8
                | Type::Int2
                | Type::Int4
                | Type::Int8
                | Type::Text
                | Type::Name
        ) | (
            Type::Unknown | Type::Text | Type::Name | Type::Int2 | Type::Int4 | Type::Int8,
            Type::Numeric
        )
    ) {
        return Ok(());
    }
    Err(SqlError::new(
        "42846",
        format!(
            "cannot cast type {} to {}",
            source.display_name(),
            target.display_name()
        ),
    ))
}

pub fn cast(
    value: Value,
    source: Type,
    target: Type,
    explicit: bool,
    context: EvaluationContext,
) -> Result<Value> {
    validate_cast(source, target)?;
    if value == Value::Null {
        return Ok(value);
    }
    match (value, target) {
        (Value::Numeric(v), Type::Numeric) => Ok(Value::Numeric(v)),
        (Value::Text(v), Type::Numeric) => Ok(Value::Numeric(input(&v)?)),
        (Value::Integer(v), Type::Numeric) => Ok(Value::Numeric(input(&v.to_string())?)),
        (Value::Numeric(v), Type::Float8) => Ok(Value::Float8(super::float8::input(&v.output())?)),
        (Value::Numeric(v), Type::Int2 | Type::Int4 | Type::Int8) => {
            Ok(Value::Integer(v.integer(target)?))
        }
        (Value::Numeric(v), _) => cast_context(
            Value::Text(v.output()),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("XX000", "invalid numeric conversion")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn exact_values_scale_order_and_rounding() {
        assert_eq!(input("1.000").unwrap(), input("1").unwrap());
        assert_ne!(
            input("1.000").unwrap().output(),
            input("1").unwrap().output()
        );
        assert!(input("9007199254740993.0").unwrap() > input("9007199254740992.0").unwrap());
        for (value, expected) in [
            ("2.5", 3),
            ("-2.5", -3),
            ("0.49999999999999999", 0),
            ("-0.500", -1),
            ("1e-100", 0),
        ] {
            assert_eq!(input(value).unwrap().integer(Type::Int8).unwrap(), expected);
        }
        assert_eq!(input("-0.000").unwrap().output(), "0.000");
        for value in ["9223372036854775807.5", "-9223372036854775808.5"] {
            assert_eq!(
                input(value).unwrap().integer(Type::Int8).unwrap_err().code,
                "22003"
            );
        }
    }

    #[test]
    fn bounded_input_and_deserialization_fail_closed() {
        for value in ["", ".", "1e", "1e+", "1.2.3", "--1", "1\0", "1e1_0", "x"] {
            assert_eq!(input(value).unwrap_err().code, "22P02", "{value:?}");
            assert!(
                serde_json::from_str::<Numeric>(&serde_json::to_string(value).unwrap()).is_err()
            );
        }
        for value in ["1e4096", "1e-4096", &"1".repeat(4097)] {
            assert_eq!(input(value).unwrap_err().code, "54000");
        }
        assert!(input("1e4095").unwrap().valid());
        assert!(input("0.000").unwrap().valid());
        assert_eq!(input("NaN").unwrap_err().code, "0A000");
    }

    #[test]
    fn defaults_retain_numeric_source_and_execute_casts_when_used() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE decimals (id int, n numeric DEFAULT 1.000, f float8 DEFAULT 0.0, i int DEFAULT 2.5)",&mut catalog).unwrap();
        run("INSERT INTO decimals (id) VALUES (1)", &mut catalog).unwrap();
        let result = run("SELECT n::text,f,i FROM decimals", &mut catalog).unwrap();
        assert_eq!(result.rows[0][0], Value::Text("1.000".into()));
        assert_eq!(result.rows[0][2], Value::Integer(3));
        run(
            "ALTER TABLE decimals ALTER COLUMN f SET DEFAULT 1e400",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            run("INSERT INTO decimals (id) VALUES (2)", &mut catalog)
                .err()
                .unwrap()
                .code,
            "22003"
        );
        assert_eq!(
            run("SELECT * FROM decimals", &mut catalog)
                .unwrap()
                .rows
                .len(),
            1
        );
        let serialized = serde_json::to_vec(&catalog).unwrap();
        let mut restored: Catalog = serde_json::from_slice(&serialized).unwrap();
        restored.validate().unwrap();
        assert_eq!(
            run("INSERT INTO decimals (id) VALUES (3)", &mut restored)
                .err()
                .unwrap()
                .code,
            "22003"
        );
    }
}
