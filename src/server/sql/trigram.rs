//! PostgreSQL pg_trgm scalar primitives for the pinned libc C locale.
use super::types::{Result, SqlError};

pub const MAX_INPUT_BYTES: usize = 1024 * 1024;

pub fn extract(text: &str) -> Result<Vec<[u8; 3]>> {
    if text.len() > MAX_INPUT_BYTES {
        return Err(SqlError::new("54000", "trigram input exceeds 1 MiB"));
    }
    if text.as_bytes().contains(&0) {
        return Err(SqlError::new("22021", "invalid UTF8 NUL"));
    }
    // A word of length n emits n+1 trigrams. Separators pay for the extra
    // trigram of every word after the first, bounding allocation by len+1.
    let mut result = Vec::with_capacity(text.len() + 1);
    for word in text.as_bytes().split(|b| !b.is_ascii_alphanumeric()) {
        if word.is_empty() {
            continue;
        }
        let mut window = [b' '; 3];
        for byte in word.iter().copied().chain(std::iter::once(b' ')) {
            window.rotate_left(1);
            window[2] = byte.to_ascii_lowercase();
            result.push(window);
        }
    }
    result.sort_unstable();
    result.dedup();
    Ok(result)
}

pub fn similarity(left: &str, right: &str) -> Result<f32> {
    let left = extract(left)?;
    let right = extract(right)?;
    if left.is_empty() || right.is_empty() {
        return Ok(0.0);
    }
    let (mut i, mut j, mut common) = (0, 0, 0);
    while i < left.len() && j < right.len() {
        match left[i].cmp(&right[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                common += 1;
                i += 1;
                j += 1;
            }
        }
    }
    Ok(common as f32 / (left.len() + right.len() - common) as f32)
}

pub fn distance(left: &str, right: &str) -> Result<f32> {
    Ok(1.0 - similarity(left, right)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_case_padding_and_c_locale() {
        assert_eq!(
            extract("cat").unwrap(),
            [*b"  c", *b" ca", *b"at ", *b"cat"]
        );
        assert_eq!(extract("a").unwrap(), [*b"  a", *b" a "]);
        assert_eq!(extract("CAT cat").unwrap(), extract("cat").unwrap());
        for input in ["foo-bar", "foo_bar", "foo\tbar", "foo猫bar"] {
            assert_eq!(extract(input).unwrap(), extract("foo bar").unwrap());
        }
        assert_eq!(extract("café").unwrap(), extract("caf").unwrap());
        for input in ["", "猫", "!!!", "  "] {
            assert!(extract(input).unwrap().is_empty());
            assert_eq!(similarity(input, input).unwrap(), 0.0);
            assert_eq!(distance(input, input).unwrap(), 1.0);
        }
        assert_eq!(similarity("cat", "cats").unwrap(), 0.5);
        assert_eq!(similarity("cat", "CAT cat").unwrap(), 1.0);
        assert_eq!(similarity("cat", "dog").unwrap(), 0.0);
    }

    #[test]
    fn input_bounds_and_nul() {
        let max = "a".repeat(MAX_INPUT_BYTES);
        assert_eq!(extract(&max).unwrap().len(), 4);
        assert_eq!(extract(&(max + "a")).unwrap_err().code, "54000");
        assert_eq!(extract("a\0b").unwrap_err().code, "22021");
        assert_eq!(similarity("", "\0").unwrap_err().code, "22021");
        let words = "a ".repeat(MAX_INPUT_BYTES / 2);
        assert_eq!(extract(&words).unwrap(), extract("a").unwrap());
    }

    #[test]
    fn exhaustive_short_inputs_stay_canonical() {
        let alphabet = ['a', 'A', 'b', '0', ' ', '_', '猫'];
        for mut n in 0..7usize.pow(5) {
            let mut input = String::new();
            for _ in 0..5 {
                input.push(alphabet[n % alphabet.len()]);
                n /= alphabet.len();
            }
            let grams = extract(&input).unwrap();
            assert!(grams.windows(2).all(|w| w[0] < w[1]));
            assert!(
                grams
                    .iter()
                    .flatten()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b' ')
            );
            assert!(grams.len() <= input.len() + 1);
            let self_similarity = if grams.is_empty() { 0.0 } else { 1.0 };
            assert_eq!(similarity(&input, &input).unwrap(), self_similarity);
        }
    }

    #[test]
    #[ignore = "requires generated live PostgreSQL reference observations"]
    fn postgres_trigram_contract() {
        let path = std::env::var("SQUEAL_TRIGRAM_REFERENCE").expect("reference path required");
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let extraction = data["extraction"].as_array().unwrap();
        let pairs = data["pairs"].as_array().unwrap();
        assert_eq!(extraction.len(), 420);
        assert_eq!(pairs.len(), 308);
        for case in extraction {
            let input = case["input"].as_str().unwrap();
            let actual: Vec<String> = extract(input)
                .unwrap()
                .into_iter()
                .map(|g| String::from_utf8(g.to_vec()).unwrap())
                .collect();
            assert_eq!(
                serde_json::to_value(actual).unwrap(),
                case["trigrams"],
                "{input:?}"
            );
        }
        for case in pairs {
            let a = case["left"].as_str().unwrap();
            let b = case["right"].as_str().unwrap();
            for (name, value) in [
                ("similarity", similarity(a, b).unwrap()),
                ("distance", distance(a, b).unwrap()),
            ] {
                assert_eq!(
                    format!("{:08x}", value.to_bits()),
                    case[name].as_str().unwrap(),
                    "{name}({a:?}, {b:?})"
                );
            }
        }
    }
}
