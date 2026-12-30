//! The on-disk value is one bounded canonical multirange literal.
//! Decoding range components individually keeps malformed records from
//! representing recursive Value trees or silently normalizing during replay.
use super::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub(in crate::sql) fn unsupported(ty: Type) -> bool {
    matches!(ty, Type::MultiRange(kind) if !supported(kind.range()))
}

fn supported(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Numeric | Kind::Int8 | Kind::Date | Kind::Timestamp | Kind::Timestamptz
    ) || matches!(kind, Kind::User(oid, def) if oid >= 16384 && def.has_companion())
}

pub(in crate::sql) fn valid(parts: &[Value], kind: Kind) -> bool {
    if !supported(kind) {
        return false;
    }
    let mut previous: Option<&Bounds> = None;
    for part in parts {
        let Value::Range(r) = part else { return false };
        let Some(bounds) = &r.bounds else {
            return false;
        };
        if r.kind != kind {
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
    // Empty values carry no endpoints and can use the original string format.
    let kind = match parts.first() {
        Some(Value::Range(r)) => r.kind,
        _ => Kind::Numeric,
    };
    if !valid(parts, kind) {
        return Err(serde::ser::Error::custom("invalid multirange components"));
    }
    let text = output(parts, Default::default());
    if text.len() > kind.text_limit() {
        return Err(serde::ser::Error::custom(
            "stored multirange exceeds input limit",
        ));
    }
    if kind == Kind::Numeric {
        s.serialize_str(&text)
    } else {
        (kind, text).serialize(s)
    }
}

pub(in crate::sql) fn deserialize<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<Value>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Numeric(String),
        Tagged(Kind, String),
    }
    let (kind, text) = match Stored::deserialize(d)? {
        Stored::Numeric(text) => (Kind::Numeric, text),
        Stored::Tagged(kind, text) if kind != Kind::Numeric && supported(kind) && text != "{}" => {
            (kind, text)
        }
        _ => return Err(serde::de::Error::custom("invalid multirange tag")),
    };
    let parts = int4range::parse_parts(&text, kind.text_limit(), |part| {
        let range = Range::try_from((kind, part.to_owned()))
            .map_err(|message| SqlError::new("22P02", message))?;
        Ok(Value::Range(Box::new(range)))
    })
    .map_err(|e| serde::de::Error::custom(e.message))?;
    if !valid(&parts, kind) || output(&parts, Default::default()) != text {
        return Err(serde::de::Error::custom("noncanonical stored multirange"));
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_multirange_storage_preserves_identity() {
        let kind = MultiKind::User(16384, Definition::Int4);
        let v = kind.input("{[2,5],(8,10)}", Default::default()).unwrap();
        let json = serde_json::to_string(&v).unwrap();
        let restored: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, v);
        let Value::MultiRange(parts) = restored else {
            unreachable!()
        };
        assert!(valid(&parts, kind.range()));
        assert!(!valid(&parts, Kind::User(16386, Definition::Int4)));
        assert!(!valid(&parts, Kind::Numeric));
        for bad in [
            json.replace("16384", "0"),
            json.replace("Int4", "Varbit"),
            json.replace("{[2,5],(8,10)}", "{}"),
            json.replace("[2,5]", "[02,5]"),
            json.replace("(8,10)", "(5,10)"),
        ] {
            assert!(serde_json::from_str::<Value>(&bad).is_err(), "{bad}");
        }
    }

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
