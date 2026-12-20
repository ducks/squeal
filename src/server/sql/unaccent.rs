//! Default PostgreSQL 18.7 rules only; custom dictionaries need a separate contract.
use super::types::{Result, SqlError};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const RULES: &str = include_str!("unaccent_data/unaccent.rules");
pub const MAX_BYTES: usize = 1024 * 1024;

fn rules() -> &'static BTreeMap<char, String> {
    static MAP: OnceLock<BTreeMap<char, String>> = OnceLock::new();
    MAP.get_or_init(|| {
        RULES
            .lines()
            .map(|line| {
                let mut parts = line.splitn(2, '\t');
                let source = parts.next().unwrap();
                // All pinned sources are single Unicode scalars, verified below.
                let replacement = parts.next().unwrap_or("");
                let replacement = if replacement.starts_with('"') {
                    replacement[1..replacement.len() - 1].replace("\"\"", "\"")
                } else {
                    replacement.to_owned()
                };
                (source.chars().next().unwrap(), replacement)
            })
            .collect()
    })
}

pub fn transform(input: &str) -> Result<String> {
    if input.len() > MAX_BYTES {
        return Err(SqlError::new("54000", "unaccent input exceeds 1 MiB"));
    }
    if input.contains('\0') {
        return Err(SqlError::new("22021", "invalid UTF8 NUL"));
    }
    let map = rules();
    let mut output = String::with_capacity(input.len());
    for character in input.chars() {
        let mut buffer = [0; 4];
        let replacement = map
            .get(&character)
            .map(String::as_str)
            .unwrap_or_else(|| character.encode_utf8(&mut buffer));
        if output.len() + replacement.len() > MAX_BYTES {
            return Err(SqlError::new("54000", "unaccent output exceeds 1 MiB"));
        }
        output.push_str(replacement);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_rule_shape() {
        assert_eq!(RULES.lines().count(), 2661);
        assert_eq!(rules().len(), 2661);
        for line in RULES.lines() {
            let mut parts = line.split('\t');
            assert_eq!(parts.next().unwrap().chars().count(), 1);
            let target = parts.next().unwrap_or("");
            assert!(parts.next().is_none());
            if target.starts_with('"') {
                assert!(target.ends_with('"'));
                assert!(
                    !target[1..target.len() - 1]
                        .replace("\"\"", "")
                        .contains('"')
                );
            } else {
                assert!(!target.chars().any(char::is_whitespace));
            }
        }
    }

    #[test]
    fn transformations_and_bounds() {
        assert_eq!(
            transform("Hôtel Æsir e\u{301} 1½ 〝 猫").unwrap(),
            "Hotel AEsir e 1 1/2 \" 猫"
        );
        assert_eq!(transform("").unwrap(), "");
        assert_eq!(transform(&"a".repeat(MAX_BYTES)).unwrap().len(), MAX_BYTES);
        assert!(transform(&"a".repeat(MAX_BYTES + 1)).is_err());
        assert!(transform(&"½".repeat(MAX_BYTES / 2)).is_err());
        assert!(transform("a\0b").is_err());
    }

    #[test]
    #[ignore = "requires live PostgreSQL observations"]
    fn postgres_unaccent_contract() {
        let path = std::env::var("SQUEAL_UNACCENT_REFERENCE").unwrap();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let cases = data["cases"].as_array().unwrap();
        assert!(cases.len() >= 3000);
        for case in cases {
            let input = case["input"].as_str().unwrap();
            assert_eq!(
                transform(input).unwrap(),
                case["output"].as_str().unwrap(),
                "{input:?}"
            );
        }
    }
}
