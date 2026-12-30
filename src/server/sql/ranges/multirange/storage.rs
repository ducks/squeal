//! The on-disk value is one bounded canonical numeric multirange literal.
//! Decoding range components individually keeps malformed records from
//! representing recursive Value trees or silently normalizing during replay.
use super::*;
use serde::{Deserialize, Deserializer, Serializer};

pub(in crate::sql) fn unsupported(ty: Type) -> bool {
    matches!(ty, Type::Int4MultiRange | Type::MultiRange(_)) && ty != NUMERIC
}

pub(in crate::sql) fn valid(parts: &[Value]) -> bool {
    let mut previous: Option<&Bounds> = None;
    for part in parts {
        let Value::Range(r) = part else { return false };
        let Some(bounds) = &r.bounds else {
            return false;
        };
        if r.kind != Kind::Numeric {
            return false;
        }
        if let Some(prev) = previous {
            // Equal endpoints are separate only if neither includes the point.
            match (&prev.upper, &bounds.lower) {
                (Upper::Finite(x, xi), Some((y, Reverse(yi))))
                    if x < y || (x == y && !xi && !yi) => {}
                _ => return false,
            }
        }
        previous = Some(bounds);
    }
    true
}

pub(in crate::sql) fn serialize<S: Serializer>(
    parts: &[Value],
    s: S,
) -> std::result::Result<S::Ok, S::Error> {
    if !valid(parts) {
        return Err(serde::ser::Error::custom(
            "invalid numeric multirange components",
        ));
    }
    let text = output(parts, Default::default());
    if text.len() > int4range::MAX_INPUT {
        return Err(serde::ser::Error::custom(
            "stored multirange exceeds input limit",
        ));
    }
    s.serialize_str(&text)
}

pub(in crate::sql) fn deserialize<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<Value>, D::Error> {
    let text = String::deserialize(d)?;
    let parts = int4range::parse_parts(&text, |part| {
        let range = Range::try_from((Kind::Numeric, part.to_owned()))
            .map_err(|message| SqlError::new("22P02", message))?;
        Ok(Value::Range(Box::new(range)))
    })
    .map_err(|e| serde::de::Error::custom(e.message))?;
    if !valid(&parts) || output(&parts, Default::default()) != text {
        return Err(serde::de::Error::custom(
            "noncanonical stored numeric multirange",
        ));
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_multirange_storage_requires_canonical_components() {
        for text in ["{}", "{(,1.00),(1.00,)}", "{[0,0],[2,3)}", "{[NaN,NaN]}"] {
            let value = MultiKind::Numeric.input(text, Default::default()).unwrap();
            let json = serde_json::to_string(&value).unwrap();
            let restored: Value = serde_json::from_str(&json).unwrap();
            assert_eq!(restored.wire().unwrap(), text);
        }
        for input in [
            "{empty}",
            "{[2,3),[1,2)}",
            "{[1,2],[2,4)}",
            "{[1,2),[2,4)}",
            "{[01,3)}",
            "{[1,2), [3,4)}",
            "{[1,2}",
            "{[1e90000,)}",
        ] {
            let json = serde_json::json!({"MultiRange":input});
            assert!(serde_json::from_value::<Value>(json).is_err(), "{input}");
        }
        assert!(serde_json::from_str::<Value>(r#"{"MultiRange":[{"MultiRange":"{}"}]}"#).is_err());
    }
}
