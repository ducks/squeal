use super::{Result, SqlError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Timeout {
    pub millis: u32,
    pub display: String,
}

impl Default for Timeout {
    fn default() -> Self {
        Self {
            millis: 0,
            display: "0".into(),
        }
    }
}

impl Timeout {
    pub fn parse(name: &str, input: &str) -> Result<Self> {
        let invalid = || {
            SqlError::new(
                "22023",
                format!("invalid value for parameter \"{name}\": \"{input}\""),
            )
        };
        let value = input.trim_matches(|c: char| c.is_ascii_whitespace());
        let negative = value.starts_with('-');
        let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
        let (radix, digits) = if let Some(hex) = digits
            .strip_prefix("0x")
            .or_else(|| digits.strip_prefix("0X"))
        {
            (16, hex)
        } else if digits.starts_with('0') {
            (8, digits)
        } else {
            (10, digits)
        };
        let count = digits
            .bytes()
            .take_while(|b| {
                if radix == 16 {
                    b.is_ascii_hexdigit()
                } else {
                    b.is_ascii_digit()
                }
            })
            .count();
        if digits[count..].starts_with(['.', 'e', 'E']) {
            return Err(SqlError::new(
                "0A000",
                "fractional and exponent timeout values are not supported",
            ));
        }
        if count == 0 {
            return Err(invalid());
        }
        let number = i128::from_str_radix(&digits[..count], radix).map_err(|_| invalid())?;
        let number = if negative { -number } else { number };
        let unit = digits[count..].trim_matches(|c: char| c.is_ascii_whitespace());
        let (multiplier, divisor) = match unit {
            "" | "ms" => (1_i128, 1_i128),
            "us" => (1, 1000),
            "s" => (1000, 1),
            "min" => (60_000, 1),
            "h" => (3_600_000, 1),
            "d" => (86_400_000, 1),
            _ => return Err(invalid().hint("Valid units for this parameter are \"us\", \"ms\", \"s\", \"min\", \"h\", and \"d\".")),
        };
        let scaled = number.checked_mul(multiplier).ok_or_else(invalid)?;
        let mut rounded = scaled / divisor;
        let remainder = scaled % divisor;
        if remainder.abs() * 2 > divisor || (remainder.abs() * 2 == divisor && rounded % 2 != 0) {
            rounded += scaled.signum();
        }
        if rounded < i32::MIN as i128 || rounded > i32::MAX as i128 {
            return Err(invalid().hint("Value exceeds integer range."));
        }
        if rounded < 0 {
            return Err(SqlError::new(
                "22023",
                format!(
                    "{rounded} ms is outside the valid range for parameter \"{name}\" (0 ms .. 2147483647 ms)"
                ),
            ));
        }
        let millis = rounded as u32;
        let display = if millis == 0 {
            "0".into()
        } else {
            let (unit, size) = [
                ("d", 86_400_000),
                ("h", 3_600_000),
                ("min", 60_000),
                ("s", 1000),
                ("ms", 1),
            ]
            .into_iter()
            .find(|(_, size)| millis % size == 0)
            .unwrap();
            format!("{}{unit}", millis / size)
        };
        Ok(Self { millis, display })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integer_units_round_and_render_without_overflow() {
        for (input, millis, display) in [
            ("0", 0, "0"),
            ("+010", 8, "8ms"),
            ("0x10", 16, "16ms"),
            ("500us", 0, "0"),
            ("1500us", 2, "2ms"),
            ("2500us", 2, "2ms"),
            ("-500us", 0, "0"),
            ("60s", 60_000, "1min"),
            ("24h", 86_400_000, "1d"),
            ("2147483647", 2_147_483_647, "2147483647ms"),
        ] {
            let value = Timeout::parse("lock_timeout", input).unwrap();
            assert_eq!((value.millis, value.display.as_str()), (millis, display));
            assert_eq!(
                Timeout::parse("lock_timeout", &value.display).unwrap(),
                value
            );
        }
        for input in [
            "-1",
            "2147483648",
            "999999999999999999999999999999999999999999d",
            "1MS",
            "1 s junk",
            "",
            "09",
        ] {
            assert_eq!(
                Timeout::parse("lock_timeout", input).unwrap_err().code,
                "22023"
            );
        }
        for input in [".5", "1.0s", "1e3"] {
            assert_eq!(
                Timeout::parse("lock_timeout", input).unwrap_err().code,
                "0A000"
            );
        }
    }
}
