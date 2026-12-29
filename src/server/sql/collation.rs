use super::types::*;
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Locale {
    C,
    Utf8,
    Unicode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    Upper,
    Lower,
    Title,
    Fold,
}

impl Locale {
    pub fn parse(locale: &str) -> Result<Self> {
        match locale {
            "C" => Ok(Self::C),
            "C.UTF-8" | "C.UTF8" => Ok(Self::Utf8),
            "PG_UNICODE_FAST" => Ok(Self::Unicode),
            _ => Err(SqlError::new(
                "42809",
                format!("invalid locale name \"{locale}\" for builtin provider"),
            )),
        }
    }
    pub fn builtin(name: &str) -> Option<Self> {
        match name {
            "C" | "default" | "POSIX" => Some(Self::C),
            "pg_c_utf8" => Some(Self::Utf8),
            "pg_unicode_fast" => Some(Self::Unicode),
            _ => None,
        }
    }
    fn word(self, c: char) -> bool {
        self.alpha(c) || self.digit(c)
    }
    fn alpha(self, c: char) -> bool {
        if self == Self::C {
            c.is_ascii_alphabetic()
        } else {
            c.is_alphabetic()
        }
    }
    fn digit(self, c: char) -> bool {
        if self == Self::Unicode {
            c.general_category() == unicode_properties::GeneralCategory::DecimalNumber
        } else {
            c.is_ascii_digit()
        }
    }
    fn class(self, name: &str, c: char) -> bool {
        match name {
            "upper" => {
                if self == Self::C {
                    c.is_ascii_uppercase()
                } else {
                    c.is_uppercase()
                }
            }
            "lower" => {
                if self == Self::C {
                    c.is_ascii_lowercase()
                } else {
                    c.is_lowercase()
                }
            }
            "digit" => self.digit(c),
            "alpha" => self.alpha(c),
            "alnum" => self.word(c),
            "punct" => match self {
                Self::C => c.is_ascii_punctuation(),
                Self::Utf8 => matches!(
                    c.general_category_group(),
                    GeneralCategoryGroup::Punctuation | GeneralCategoryGroup::Symbol
                ),
                Self::Unicode => c.general_category_group() == GeneralCategoryGroup::Punctuation,
            },
            _ => false,
        }
    }
    pub fn matches(self, input: &str, pattern: &str, insensitive: bool) -> Result<bool> {
        let class = if pattern == "\\d" {
            Some("digit")
        } else {
            pattern
                .strip_prefix("[[:")
                .and_then(|s| s.strip_suffix(":]]"))
        };
        if let Some(name @ ("alpha" | "digit" | "upper" | "lower" | "alnum" | "punct")) = class {
            return Ok(input.chars().any(|c| self.class(name, c)));
        }
        if !insensitive {
            return super::text_search_fields::matches(input, pattern);
        }
        if pattern.len() > 4096 {
            return Err(SqlError::new("54000", "regular expression too long"));
        }
        let regex = regex::RegexBuilder::new(pattern)
            .case_insensitive(true)
            .unicode(self != Self::C)
            .size_limit(1 << 20)
            .build()
            .map_err(|e| SqlError::new("2201B", format!("invalid regular expression: {e}")))?;
        Ok(regex.is_match(input))
    }

    pub fn apply(self, op: Transform, input: &str) -> String {
        use Transform::*;
        if self == Self::Unicode {
            match op {
                Lower => return input.to_lowercase(),
                Upper => return input.to_uppercase(),
                _ => (),
            }
        }
        let mut output = String::with_capacity(input.len());
        // Full lowercase depends on surrounding characters for Greek final
        // sigma. Keep the original word initials for the titlecase mapping.
        let lower = (self == Self::Unicode && op == Title).then(|| input.to_lowercase());
        let mut lowercase = lower.as_deref().map(str::chars);
        let mut in_word = false;
        for c in input.chars() {
            let kind = match op {
                Title if in_word => Lower,
                Title if self != Self::Unicode => Upper,
                _ => op,
            };
            in_word = self.word(c);
            if let Some(chars) = lowercase.as_mut() {
                for mapped in chars.by_ref().take(c.to_lowercase().count()) {
                    if kind == Lower {
                        output.push(mapped);
                    }
                }
                if kind == Lower {
                    continue;
                }
            }
            if self == Self::C {
                output.push(if matches!(kind, Upper) {
                    c.to_ascii_uppercase()
                } else {
                    c.to_ascii_lowercase()
                });
                continue;
            }
            if let Some(mapped) = super::case_data::mapping(c, kind, self == Self::Unicode) {
                output.push_str(mapped);
                continue;
            }
            match kind {
                Lower | Fold => output.extend(c.to_lowercase()),
                Title | Upper => output.extend(c.to_uppercase()),
            }
        }
        output
    }
}

pub fn locale(ty: Type) -> Locale {
    if let Type::Collated(loc) = ty {
        loc
    } else {
        Locale::C
    }
}
