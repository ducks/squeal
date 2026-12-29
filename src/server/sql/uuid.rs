use super::types::*;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "String", into = "String")]
pub struct Uuid([u8; 16]);

impl TryFrom<String> for Uuid {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        let parsed = input(&value).map_err(|error| error.message)?;
        if parsed.output() != value {
            return Err("noncanonical stored uuid".into());
        }
        Ok(parsed)
    }
}
impl From<Uuid> for String {
    fn from(value: Uuid) -> String {
        value.output()
    }
}

pub fn input(original: &str) -> Result<Uuid> {
    let invalid = || {
        SqlError::new(
            "22P02",
            format!("invalid input syntax for type uuid: \"{original}\""),
        )
    };
    let bytes = original.as_bytes();
    let braces = bytes.first() == Some(&b'{');
    let mut offset = usize::from(braces);
    let mut value = [0u8; 16];
    for (i, byte) in value.iter_mut().enumerate() {
        let pair = bytes.get(offset..offset + 2).ok_or_else(invalid)?;
        let digit = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        };
        *byte = (digit(pair[0]).ok_or_else(invalid)? << 4) | digit(pair[1]).ok_or_else(invalid)?;
        offset += 2;
        if i % 2 == 1 && i < 15 && bytes.get(offset) == Some(&b'-') {
            offset += 1;
        }
    }
    if braces {
        if bytes.get(offset) != Some(&b'}') {
            return Err(invalid());
        }
        offset += 1;
    }
    if offset != bytes.len() {
        return Err(invalid());
    }
    Ok(Uuid(value))
}

pub fn random() -> Result<Uuid> {
    let failure = || SqlError::new("XX000", "could not generate random values");
    if crate::fault::selected("uuid_entropy") {
        return Err(failure());
    }
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| failure())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(Uuid(bytes))
}

impl Uuid {
    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
    pub(super) fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
    pub fn binary(&self) -> Vec<u8> {
        self.0.to_vec()
    }
    pub fn output(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(36);
        for (i, byte) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                out.push('-');
            }
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 15) as usize] as char);
        }
        out
    }
}

const UNIX_OFFSET: i64 = 946_684_800_000_000;

fn v7(shift: Option<&str>, context: EvaluationContext) -> Result<Uuid> {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::SystemTime;
    static LAST: AtomicU64 = AtomicU64::new(0);
    let range = || {
        SqlError::new("22008", "timestamp out of range for UUID version 7").detail(
            "UUID version 7 supports timestamps from 1970-01-01 to approximately year 10889.",
        )
    };
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|v| u64::try_from(v.as_micros()).ok())
        .ok_or_else(range)?;
    // Advance by at least one microsecond when the wall clock repeats or goes backwards.
    let next = |last: u64| now.max(last.saturating_add(1));
    let mut prior = LAST.load(Ordering::Relaxed);
    let timestamp = loop {
        let candidate = next(prior);
        match LAST.compare_exchange_weak(prior, candidate, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break candidate,
            Err(observed) => prior = observed,
        }
    };
    let mut us = i64::try_from(timestamp).map_err(|_| range())? - UNIX_OFFSET;
    if let Some(shift) = shift {
        if shift.ends_with("infinity") {
            return Err(
                SqlError::new("22008", "interval out of range for UUID version 7")
                    .detail("UUID version 7 does not support infinite intervals."),
            );
        }
        us = super::clock_types::shift(us, shift, context.timezone)?;
    }
    let unix = us
        .checked_add(UNIX_OFFSET)
        .filter(|n| (0..(1_i64 << 48) * 1000).contains(n))
        .ok_or_else(range)?;
    let mut bytes = random()?.0;
    bytes[..6].copy_from_slice(&(unix / 1000).to_be_bytes()[2..]);
    let fraction = ((unix % 1000) * 4096 / 1000) as u16;
    bytes[6..8].copy_from_slice(&(0x7000 | fraction).to_be_bytes());
    Ok(Uuid(bytes))
}

impl Uuid {
    fn version(self) -> Option<u8> {
        (self.0[8] & 0xc0 == 0x80).then_some(self.0[6] >> 4)
    }

    fn timestamp(self) -> Option<i64> {
        let b = self.0;
        match self.version()? {
            1 => {
                // UUIDv1 stores 100 ns ticks since 1582-10-15 in low, middle, high order.
                let ticks =
                    i64::from_be_bytes([b[6] & 15, b[7], b[4], b[5], b[0], b[1], b[2], b[3]]);
                Some(ticks / 10 - 13_165_977_600_000_000)
            }
            7 => Some(
                i64::from_be_bytes([0, 0, b[0], b[1], b[2], b[3], b[4], b[5]]) * 1000 - UNIX_OFFSET,
            ),
            _ => None,
        }
    }
}

pub(super) fn evaluate(
    function: super::functions::Function,
    arg: Option<Value>,
    context: EvaluationContext,
) -> Result<Value> {
    use super::functions::Function::*;
    Ok(match (function, arg) {
        (_, Some(Value::Null)) => Value::Null,
        (UuidV7, None) => Value::Uuid(v7(None, context)?),
        (UuidV7, Some(Value::Scalar(super::discovery::Kind::Interval, shift))) => {
            Value::Uuid(v7(Some(&shift), context)?)
        }
        (UuidExtractTimestamp, Some(Value::Uuid(v))) => {
            v.timestamp().map_or(Value::Null, Value::Timestamptz)
        }
        (UuidExtractVersion, Some(Value::Uuid(v))) => v
            .version()
            .map_or(Value::Null, |n| Value::Integer(n.into())),
        _ => return Err(SqlError::new("XX000", "invalid UUID function arguments")),
    })
}

pub fn validate_cast(source: Type, target: Type) -> Result<()> {
    let source = source.string_cast_type();
    let target = target.string_cast_type();
    if source != Type::Uuid && target != Type::Uuid {
        return Ok(());
    }
    if matches!(
        (source, target),
        (Type::Uuid, Type::Uuid | Type::Text | Type::Name)
            | (Type::Unknown | Type::Text | Type::Name, Type::Uuid)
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
    match (value, target) {
        (Value::Null, _) => Ok(Value::Null),
        (Value::Uuid(v), Type::Uuid) => Ok(Value::Uuid(v)),
        (Value::Text(v), Type::Uuid) => Ok(Value::Uuid(input(&v)?)),
        (Value::Uuid(v), _) => cast_context(
            Value::Text(v.output()),
            Type::Text,
            target,
            explicit,
            context,
        ),
        _ => Err(SqlError::new("XX000", "invalid uuid conversion")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn canonical_output_and_all_bits_roundtrip() {
        let expected = "01234567-89ab-cdef-fedc-ba9876543210";
        let value = input("{0123-4567-89AB-CDEF-FEDC-BA98-7654-3210}").unwrap();
        assert_eq!(value.output(), expected);
        assert_eq!(
            value.binary(),
            [
                1, 35, 69, 103, 137, 171, 205, 239, 254, 220, 186, 152, 118, 84, 50, 16
            ]
        );
        assert_eq!(
            serde_json::from_str::<Uuid>(&serde_json::to_string(&value).unwrap()).unwrap(),
            value
        );
        assert!(Uuid::from_bytes([0; 16]) < Uuid::from_bytes([255; 16]));
    }

    #[test]
    fn malformed_and_noncanonical_storage_is_rejected() {
        for text in [
            "",
            " 01234567-89ab-cdef-fedc-ba9876543210",
            "0123456789abcdef-fedcba9876543210-",
            "{0123456789abcdeffedcba9876543210",
            "0123456789abcdeffedcba987654321g",
            "0123456789abcdeffedcba9876543210\0",
        ] {
            assert_eq!(input(text).unwrap_err().code, "22P02", "{text:?}");
        }
        for text in [
            "bad",
            "0123456789abcdeffedcba9876543210",
            "01234567-89AB-CDEF-FEDC-BA9876543210",
            "{01234567-89ab-cdef-fedc-ba9876543210}",
        ] {
            assert!(serde_json::from_str::<Uuid>(&serde_json::to_string(text).unwrap()).is_err());
        }
    }

    #[test]
    fn stored_defaults_recover_and_unsupported_operations_fail() {
        let mut catalog = Catalog::default();
        run(
            "CREATE TABLE ids(v uuid DEFAULT '0123456789abcdeffedcba9876543210'::uuid)",
            &mut catalog,
        )
        .unwrap();
        run("INSERT INTO ids DEFAULT VALUES", &mut catalog).unwrap();
        let mut restored: Catalog =
            serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
        restored.validate().unwrap();
        assert_eq!(
            run("SELECT v::text FROM ids", &mut restored).unwrap().rows,
            vec![vec![Value::Text(
                "01234567-89ab-cdef-fedc-ba9876543210".into()
            )]]
        );
        for sql in [
            "SELECT uuidv7(1)",
            "SELECT NULL::uuid::int",
            "SELECT NULL::bytea::uuid",
        ] {
            assert!(run(sql, &mut restored).is_err(), "{sql}");
        }
    }
}
