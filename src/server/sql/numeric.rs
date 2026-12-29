mod logarithm;

use super::{decimal::Number, types::*};
use std::cmp::Ordering;

// Keep input and expanded decimal storage bounded independently of wire limits.
const MAX_DECIMAL: usize = 4096;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Numeric(Repr);

#[derive(Clone, Debug)]
enum Repr {
    NegativeInfinity,
    Finite(Number),
    Infinity,
    NaN,
}

use Repr::{Finite, Infinity, NaN, NegativeInfinity};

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
        match (&self.0, &other.0) {
            (Finite(a), Finite(b)) => a.compare(b),
            (NegativeInfinity, NegativeInfinity) | (Infinity, Infinity) | (NaN, NaN) => {
                Ordering::Equal
            }
            (NegativeInfinity, _) | (_, NaN) | (Finite(_), Infinity) => Ordering::Less,
            _ => Ordering::Greater,
        }
    }
}

pub(super) fn prefix_len(text: &str) -> Option<usize> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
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
        return None;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        let exponent = i;
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            i = exponent;
        }
    }
    Some(i + (text.len() - unsigned.len()))
}

pub fn input(original: &str) -> Result<Numeric> {
    if original.len() > MAX_DECIMAL {
        return Err(SqlError::new("54000", "numeric input limit exceeded"));
    }
    let text = original.trim_matches(|c| matches!(c, ' ' | '\t'..='\r'));
    if text.eq_ignore_ascii_case("nan") {
        return Ok(Numeric(NaN));
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if unsigned.eq_ignore_ascii_case("infinity") || unsigned.eq_ignore_ascii_case("inf") {
        return Ok(Numeric::infinity(text.starts_with('-')));
    }
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type numeric: \"{original}\""),
        )
    };
    let i = prefix_len(text).ok_or_else(invalid)?;
    if i != text.len() {
        return Err(invalid());
    }
    let number = Number::input(text.strip_prefix('+').unwrap_or(text))?;
    if number.rendered_len() > MAX_DECIMAL {
        return Err(SqlError::new("54000", "expanded numeric limit exceeded"));
    }
    Ok(Numeric(Finite(number)))
}

pub fn modifier(precision: i32, scale: i32) -> Result<Type> {
    if !(1..=1000).contains(&precision) {
        return Err(SqlError::new(
            "22023",
            format!("NUMERIC precision {precision} must be between 1 and 1000"),
        ));
    }
    if !(-1000..=1000).contains(&scale) {
        return Err(SqlError::new(
            "22023",
            format!("NUMERIC scale {scale} must be between -1000 and 1000"),
        ));
    }
    Ok(Type::NumericModified {
        precision: precision as u16,
        scale: scale as i16,
    })
}

pub fn packed_modifier(typmod: i32) -> Result<Type> {
    if typmod < 4 {
        return Ok(Type::Numeric);
    }
    let precision = (typmod - 4) >> 16;
    let scale = (((typmod - 4) & 0x7ff) ^ 1024) - 1024;
    modifier(precision, scale).map_err(|_| {
        SqlError::new(
            "0A000",
            "raw numeric type modifier outside supported precision/scale domain",
        )
    })
}

impl Numeric {
    pub(super) fn round_scale(&mut self, scale: i16) {
        let Finite(number) = &mut self.0 else { return };
        let keep = number.point + i32::from(scale);
        if keep < number.digits.len() as i32 {
            let round = keep >= 0
                && number
                    .digits
                    .as_bytes()
                    .get(keep as usize)
                    .is_some_and(|c| *c >= b'5');
            let mut digits = number.digits.as_bytes()[..keep.max(0) as usize].to_vec();
            if round {
                let mut carry = true;
                for digit in digits.iter_mut().rev() {
                    if *digit < b'9' {
                        *digit += 1;
                        carry = false;
                        break;
                    }
                    *digit = b'0';
                }
                if carry {
                    digits.insert(0, b'1');
                    number.point = if keep == 0 {
                        1 - i32::from(scale)
                    } else {
                        number.point + 1
                    };
                }
            }
            while digits.last() == Some(&b'0') {
                digits.pop();
            }
            number.digits = String::from_utf8(digits).expect("decimal digits");
        }
        number.scale = scale.max(0) as u16;
        if number.digits.is_empty() {
            number.point = 0;
            number.negative = false;
        }
    }

    pub(super) fn combine(self, other: Self, subtract: bool) -> Result<Self> {
        let (mut a, mut b) = match (self.0, other.0) {
            (Finite(a), Finite(b)) => (a, b),
            (NaN, _) | (_, NaN) => return Ok(Self(NaN)),
            (Finite(_), rhs) => {
                return Ok(if subtract {
                    Self(rhs).negate()
                } else {
                    Self(rhs)
                });
            }
            (lhs, Finite(_)) => return Ok(Self(lhs)),
            (lhs, rhs) => {
                let opposite = matches!(lhs, NegativeInfinity) != matches!(rhs, NegativeInfinity);
                return Ok(if opposite != subtract {
                    Self(NaN)
                } else {
                    Self(lhs)
                });
            }
        };
        let mut sign = a.negative;
        let rhs_sign = b.negative ^ subtract;
        let difference = sign != rhs_sign;
        a.negative = false;
        b.negative = false;
        if difference && a.compare(&b).is_lt() {
            std::mem::swap(&mut a, &mut b);
            sign = rhs_sign;
        }
        // Align significant digits by decimal exponent and leave room for a carry.
        let scale = a.scale.max(b.scale);
        let point = a.point.max(b.point).max(0) + 1;
        let width = point as usize + usize::from(scale);
        let mut columns = vec![0i8; width];
        for (n, factor) in [(&a, 1), (&b, if difference { -1 } else { 1 })] {
            for (slot, digit) in columns[(point - n.point) as usize..]
                .iter_mut()
                .zip(n.digits.bytes())
            {
                *slot += factor * (digit - b'0') as i8;
            }
        }
        for i in (1..width).rev() {
            columns[i - 1] += columns[i].div_euclid(10);
            columns[i] = columns[i].rem_euclid(10);
        }
        let mut result = Number {
            negative: false,
            point: 0,
            digits: String::new(),
            scale,
        };
        if let Some(first) = columns.iter().position(|&d| d != 0) {
            result.point = point - first as i32;
            result.negative = sign;
            while columns.last() == Some(&0) {
                columns.pop();
            }
            result.digits = columns[first..]
                .iter()
                .map(|&d| char::from(b'0' + d as u8))
                .collect();
        }
        let value = Self(Finite(result));
        if !value.valid() {
            return Err(SqlError::new("54000", "numeric result limit exceeded"));
        }
        Ok(value)
    }

    pub(super) fn is_nan(&self) -> bool {
        matches!(self.0, NaN)
    }

    pub(super) fn is_infinite(&self) -> bool {
        matches!(self.0, Infinity | NegativeInfinity)
    }

    fn infinity(negative: bool) -> Self {
        Self(if negative { NegativeInfinity } else { Infinity })
    }

    fn negative(&self) -> bool {
        match &self.0 {
            Finite(n) => n.negative,
            NegativeInfinity => true,
            _ => false,
        }
    }

    fn zero(&self) -> bool {
        matches!(&self.0, Finite(n) if n.digits.is_empty())
    }

    fn special_power(&self, exponent: &Self) -> Result<Self> {
        let one = input("1")?;
        if exponent.zero() || self == &one {
            return Ok(one);
        }
        if self.is_nan() || exponent.is_nan() {
            return Ok(Self(NaN));
        }
        if self.zero() && exponent.negative() {
            return Err(SqlError::new(
                "2201F",
                "zero raised to a negative power is undefined",
            ));
        }
        let Finite(y) = &exponent.0 else {
            return match self.clone().abs().cmp(&one) {
                Ordering::Equal => Ok(one),
                order if order.is_gt() != exponent.negative() => Ok(Self(Infinity)),
                _ => input("0"),
            };
        };
        if self.negative() && y.point < y.digits.len() as i32 {
            return Err(SqlError::new(
                "2201F",
                "a negative number raised to a non-integer power yields a complex result",
            ));
        }
        if y.negative {
            return input("0");
        }
        let odd = y.point == y.digits.len() as i32
            && y.digits.as_bytes().last().is_some_and(|d| d & 1 != 0);
        Ok(Self::infinity(self.negative() && odd))
    }

    pub(super) fn power(&self, exponent: &Self) -> Result<Self> {
        let (Finite(x), Finite(y)) = (&self.0, &exponent.0) else {
            return self.special_power(exponent);
        };
        let mut result = input("1")?;
        if !y.digits.is_empty() {
            if x.digits.is_empty() {
                if y.negative {
                    return Err(SqlError::new(
                        "2201F",
                        "zero raised to a negative power is undefined",
                    ));
                }
                result = input("0")?;
            } else if *self != result {
                let mut n = exponent.integer(Type::Int4)?;
                if !(0..=4096).contains(&n) || input(&n.to_string())? != *exponent {
                    return Err(SqlError::new("0A000", "unsupported numeric exponent"));
                }
                let mut factor = self.clone();
                while n > 0 {
                    if n & 1 != 0 {
                        result = result.multiply(&factor)?;
                    }
                    n >>= 1;
                    if n > 0 {
                        factor = factor.multiply(&factor)?;
                    }
                }
            }
        }
        let Finite(v) = &result.0 else {
            return Ok(result);
        };
        let digits = v.point.saturating_sub(1).max(0);
        let scale = (16 - digits).max(i32::from(x.scale.max(y.scale)));
        result.round_scale(scale as i16);
        if !result.valid() {
            return Err(SqlError::new("54000", "expanded numeric limit exceeded"));
        }
        Ok(result)
    }

    pub(super) fn multiply(&self, other: &Self) -> Result<Self> {
        let (Finite(a), Finite(b)) = (&self.0, &other.0) else {
            if self.is_nan() || other.is_nan() || self.zero() || other.zero() {
                return Ok(Self(NaN));
            }
            return Ok(Self::infinity(self.negative() != other.negative()));
        };
        let limit = || SqlError::new("54000", "numeric result limit exceeded");
        let mut result = Number {
            digits: String::new(),
            point: 0,
            negative: false,
            scale: a.scale + b.scale,
        };
        if !a.digits.is_empty() && !b.digits.is_empty() {
            let width = a.digits.len() + b.digits.len();
            // The product has width or width - 1 digits before removing
            // trailing zeros, which still count toward the display limit.
            if width > MAX_DECIMAL + 1 {
                return Err(limit());
            }
            // Each column accumulates at most MAX_DECIMAL products of 9 * 9.
            let mut columns = vec![0u32; width];
            for (i, x) in a.digits.bytes().enumerate() {
                for (j, y) in b.digits.bytes().enumerate() {
                    columns[i + j + 1] += u32::from(x - b'0') * u32::from(y - b'0');
                }
            }
            for i in (1..width).rev() {
                columns[i - 1] += columns[i] / 10;
                columns[i] %= 10;
            }
            let first = usize::from(columns[0] == 0);
            result.point = a.point + b.point - first as i32;
            result.negative = a.negative != b.negative;
            while columns.last() == Some(&0) {
                columns.pop();
            }
            result.digits = columns[first..]
                .iter()
                .map(|&d| char::from(b'0' + d as u8))
                .collect();
        }
        let product = Numeric(Finite(result));
        if !product.valid() {
            return Err(limit());
        }
        Ok(product)
    }

    pub(super) fn divide_integer(&self, divisor: i64) -> Result<Self> {
        let Finite(n) = &self.0 else {
            return self.divide_at_scale(divisor, 0);
        };
        if divisor == 0 {
            return Err(SqlError::new("22012", "division by zero"));
        }
        // Match numeric.c select_div_scale using the first base-10000 digit.
        fn leading(n: &Number) -> (i32, u16) {
            if n.digits.is_empty() {
                return (0, 0);
            }
            let weight = (n.point - 1).div_euclid(4);
            let width = (n.point - weight * 4) as usize;
            let first = n
                .digits
                .bytes()
                .chain(std::iter::repeat(b'0'))
                .take(width)
                .fold(0u16, |v, d| v * 10 + u16::from(d - b'0'));
            (weight, first)
        }
        let (wa, a) = leading(n);
        let (wb, b) = leading(&Number::input(&divisor.to_string())?);
        let weight = wa - wb - i32::from(a <= b);
        let scale = (16 - 4 * weight).max(i32::from(n.scale)).min(1000);
        self.divide_at_scale(divisor, scale)
    }

    pub(super) fn divide_rounded(&self, divisor: i64) -> Result<Self> {
        self.divide_at_scale(divisor, 0)
    }

    fn divide_at_scale(&self, divisor: i64, scale: i32) -> Result<Self> {
        if self.is_nan() {
            return Ok(Self(NaN));
        }
        if divisor == 0 {
            return Err(SqlError::new("22012", "division by zero"));
        }
        let Finite(n) = &self.0 else {
            return Ok(Self::infinity(self.negative() != (divisor < 0)));
        };
        let divisor_abs = u128::from(divisor.unsigned_abs());
        let mut remainder = 0u128;
        let mut digits = String::new();
        // One guard digit suffices for numeric rounding away from zero at ties.
        for d in n
            .digits
            .bytes()
            .chain(std::iter::repeat(b'0'))
            .take((n.point + scale + 1).max(0) as usize)
        {
            remainder = remainder * 10 + u128::from(d - b'0');
            digits.push(char::from(b'0' + (remainder / divisor_abs) as u8));
            remainder %= divisor_abs;
        }
        let significant = digits.trim_start_matches('0');
        let point = n.point - (digits.len() - significant.len()) as i32;
        let mut quotient = Numeric(Finite(Number {
            digits: significant.trim_end_matches('0').to_owned(),
            point,
            negative: n.negative != (divisor < 0),
            scale: 0,
        }));
        quotient.round_scale(scale as i16);
        if !quotient.valid() {
            return Err(SqlError::new("54000", "numeric result limit exceeded"));
        }
        Ok(quotient)
    }

    pub fn apply(mut self, target: Type) -> Result<Self> {
        let Type::NumericModified { precision, scale } = target else {
            return Ok(self);
        };
        modifier(i32::from(precision), i32::from(scale))?;
        self.round_scale(scale);
        if self.is_infinite() {
            return Err(SqlError::new("22003", "numeric field overflow").detail(format!("A field with precision {precision}, scale {scale} cannot hold an infinite value.")));
        }
        let Finite(number) = &self.0 else {
            return Ok(self);
        };
        let maxdigits = i32::from(precision) - i32::from(scale);
        if !number.digits.is_empty() && number.point > maxdigits {
            let bound = if maxdigits == 0 {
                "1".into()
            } else {
                format!("10^{maxdigits}")
            };
            return Err(SqlError::new("22003","numeric field overflow").detail(format!("A field with precision {precision}, scale {scale} must round to an absolute value less than {bound}.")));
        }
        if !self.valid() {
            return Err(SqlError::new("54000", "expanded numeric limit exceeded"));
        }
        Ok(self)
    }
    pub fn valid_for(&self, ty: Type) -> bool {
        self.valid()
            && ty.valid_numeric_modifier()
            && self
                .clone()
                .apply(ty)
                .is_ok_and(|rounded| rounded.output() == self.output())
    }

    pub fn output(&self) -> String {
        let n = match &self.0 {
            Finite(n) => n,
            Infinity => return "Infinity".into(),
            NegativeInfinity => return "-Infinity".into(),
            NaN => return "NaN".into(),
        };
        let mut out = String::with_capacity(n.rendered_len());
        n.write(&mut out);
        out
    }
    pub fn valid(&self) -> bool {
        match &self.0 {
            Finite(n) => n.valid() && n.rendered_len() <= MAX_DECIMAL,
            _ => true,
        }
    }
    pub fn bytes(&self) -> usize {
        match &self.0 {
            Finite(n) => 48 + n.digits.len() + n.rendered_len(),
            _ => 48,
        }
    }
    pub fn abs(mut self) -> Self {
        match &mut self.0 {
            Finite(n) => n.negative = false,
            NegativeInfinity => self.0 = Infinity,
            _ => {}
        }
        self
    }
    pub fn negate(mut self) -> Self {
        match &mut self.0 {
            Finite(n) if !n.digits.is_empty() => n.negative = !n.negative,
            NegativeInfinity => self.0 = Infinity,
            Infinity => self.0 = NegativeInfinity,
            _ => {}
        }
        self
    }
    pub(super) fn adjust_lsn(&self, base: u64, subtract: bool) -> Result<u64> {
        if self.is_infinite() {
            return Err(SqlError::new("0A000", "cannot convert infinity to pg_lsn"));
        }
        let Finite(n) = &self.0 else {
            let message = if subtract {
                "cannot subtract NaN from pg_lsn"
            } else {
                "cannot add NaN to pg_lsn"
            };
            return Err(SqlError::new("0A000", message));
        };
        let range = || SqlError::new("22023", "pg_lsn out of range");
        if n.point > 20 {
            return Err(range());
        }
        let whole = n
            .digits
            .bytes()
            .chain(std::iter::repeat(b'0'))
            .take(n.point.max(0) as usize)
            .fold(0i128, |v, c| 10 * v + i128::from(c - b'0'));
        let sign = if n.negative != subtract { -1 } else { 1 };
        let mut result = i128::from(base) + sign * whole;
        // Round the sum. Subtracting 0.5 from a positive LSN rounds
        // back up. A tie at -0.5 is out of range.
        if n.point >= 0 {
            let frac = n.digits.get(n.point as usize..).unwrap_or("");
            if frac > "5" || (frac == "5" && (sign > 0 || result <= 0)) {
                result += sign;
            }
        }
        u64::try_from(result).map_err(|_| range())
    }

    pub(super) fn integer(&self, target: Type) -> Result<i64> {
        let Finite(n) = &self.0 else {
            let value = if self.is_nan() { "NaN" } else { "infinity" };
            return Err(SqlError::new(
                "0A000",
                format!("cannot convert {value} to {}", target.display_name()),
            ));
        };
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
        let Finite(n) = &self.0 else {
            let sign = match self.0 {
                Infinity => 0xd0,
                NegativeInfinity => 0xf0,
                _ => 0xc0,
            };
            // numeric_send reads dscale through the short header mask even
            // for special values. The infinity discriminator contributes bit 5.
            let scale = if self.is_infinite() { 32 } else { 0 };
            return vec![0, 0, 0, 0, sign, 0, 0, scale];
        };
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
    if super::money::has_cast(source, target) {
        return Ok(());
    }
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if source != Type::Numeric && target != Type::Numeric {
        return Ok(());
    }
    if matches!(source, Type::Float4 | Type::Float8) && target == Type::Numeric {
        return Ok(());
    }
    if matches!(
        (source, target),
        (
            Type::Numeric,
            Type::Numeric
                | Type::Float4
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
    if !target.valid_numeric_modifier() {
        return Err(SqlError::new("22023", "invalid numeric type modifier"));
    }
    if value == Value::Null {
        return Ok(value);
    }
    if target.is_numeric() {
        let value = match value {
            Value::Numeric(v) => v,
            Value::Text(v) => input(&v)?,
            Value::Float8(v) if !v.get().is_finite() => input(&v.get().to_string())?,
            Value::Float4(v) if !v.get().is_finite() => input(&v.get().to_string())?,
            Value::Float4(_) | Value::Float8(_) => {
                return Err(SqlError::new(
                    "0A000",
                    format!(
                        "finite {} to numeric casts are not supported",
                        source.name()
                    ),
                ));
            }
            Value::Integer(v) => input(&v.to_string())?,
            _ => return Err(SqlError::new("XX000", "invalid numeric conversion")),
        };
        return Ok(Value::Numeric(value.apply(target)?));
    }
    match value {
        Value::Numeric(v) => match target {
            Type::Float4 => Ok(Value::Float4(super::float4::input(&v.output())?)),
            Type::Float8 => Ok(Value::Float8(super::float8::input(&v.output())?)),
            Type::Int2 | Type::Int4 | Type::Int8 => Ok(Value::Integer(v.integer(target)?)),
            _ => cast_context(
                Value::Text(v.output()),
                Type::Text,
                target,
                explicit,
                context,
            ),
        },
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
    fn sums_keep_scale_and_reject_unrepresentable_results() {
        let big = input("1e4095").unwrap();
        let tiny = input("1e-4094").unwrap();
        assert_eq!(big.clone().combine(tiny, false).unwrap_err().code, "54000");
        assert_eq!(big.clone().combine(big, true).unwrap().output(), "0");
        assert_eq!(
            input("0.100")
                .unwrap()
                .combine(input("0.01").unwrap(), true)
                .unwrap()
                .output(),
            "0.090"
        );
    }

    #[test]
    fn products_preserve_scale_and_enforce_rendered_limit() {
        let product = |a: &str, b: &str| input(a).unwrap().multiply(&input(b).unwrap());
        for (a, b, expected) in [
            ("-0.00", "-1.35", "0.0000"),
            ("-1.50", "0.02", "-0.0300"),
            ("-.002", "-5e2", "1.000"),
            ("99", "99", "9801"),
            ("0.85", "0.9", "0.765"),
            ("9007199254740993.0", "2.00", "18014398509481986.000"),
        ] {
            assert_eq!(product(a, b).unwrap().output(), expected);
        }
        assert_eq!(product("1e4095", "1").unwrap().output().len(), MAX_DECIMAL);
        for (a, b) in [("0e-4094", "0.0"), ("1e4095", "-1"), ("9e4095", "2")] {
            assert_eq!(product(a, b).unwrap_err().code, "54000");
        }
        assert_eq!(
            product(&"9".repeat(2049), &"1".repeat(2049))
                .unwrap_err()
                .code,
            "54000"
        );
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
        assert!(input("NaN").unwrap() > input("1e4095").unwrap());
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

#[cfg(test)]
mod typmod_tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn exact_rounding_precedes_precision_check() {
        for (text, p, s, expected) in [
            ("9.994", 3, 2, "9.99"),
            ("-2.5", 1, 0, "-3"),
            ("2.5", 1, 0, "3"),
            ("99499", 2, -3, "99000"),
            ("-150", 2, -2, "-200"),
            ("0.009994", 3, 5, "0.00999"),
            ("0.00001", 2, 4, "0.0000"),
            ("0", 1, 5, "0.00000"),
            ("-0.00005", 2, 4, "-0.0001"),
            ("99.95", 4, 1, "100.0"),
        ] {
            let value = input(text).unwrap().apply(modifier(p, s).unwrap()).unwrap();
            assert_eq!(value.output(), expected, "{text}");
            assert!(value.valid_for(modifier(p, s).unwrap()));
        }
        for (text, p, s) in [("9.995", 3, 2), ("99500", 2, -3), ("0.009995", 3, 5)] {
            let error = input(text)
                .unwrap()
                .apply(modifier(p, s).unwrap())
                .unwrap_err();
            assert_eq!(error.code, "22003");
            assert_eq!(error.message, "numeric field overflow");
        }
    }

    #[test]
    fn legacy_type_and_modified_storage_are_distinct() {
        assert_eq!(
            serde_json::to_string(&Type::Numeric).unwrap(),
            "\"Numeric\""
        );
        assert_eq!(
            serde_json::from_str::<Type>("\"Numeric\"").unwrap(),
            Type::Numeric
        );
        for (p, s) in [(1, 0), (20, 10), (2, -3), (1, 1000), (1000, -1000)] {
            let ty = modifier(p, s).unwrap();
            assert_eq!(packed_modifier(ty.typmod()).unwrap(), ty);
            assert_eq!(ty.oid(), 1700);
            assert_eq!(ty.base_type(), Type::Numeric);
        }
        assert!(!input("1.2").unwrap().valid_for(modifier(5, 2).unwrap()));
        assert!(!input("150").unwrap().valid_for(modifier(2, -2).unwrap()));
        let mut catalog = Catalog::default();
        run("CREATE TABLE n(v numeric(3,2) DEFAULT 9.995)", &mut catalog).unwrap();
        assert_eq!(
            run("INSERT INTO n DEFAULT VALUES", &mut catalog)
                .err()
                .unwrap()
                .code,
            "22003"
        );
        assert!(
            run("SELECT * FROM n", &mut catalog)
                .unwrap()
                .rows
                .is_empty()
        );
        let restored: Catalog =
            serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
        restored.validate().unwrap();
    }
}
