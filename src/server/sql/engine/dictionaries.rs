mod spelling;
use super::*;
use crate::sql::SearchPath;

const BASE: u32 = 120_000_000;
const DICTS: &[(&str, &str)] = &[
    (
        "ispell_sample",
        include_str!("../tsvector/ispell_sample.dict"),
    ),
    (
        "hunspell_sample_long",
        include_str!("../tsvector/hunspell_sample_long.dict"),
    ),
    (
        "hunspell_sample_num",
        include_str!("../tsvector/hunspell_sample_num.dict"),
    ),
];
const AFFIXES: &[(&str, &str)] = &[
    (
        "ispell_sample",
        include_str!("../tsvector/ispell_sample.affix"),
    ),
    (
        "hunspell_sample_long",
        include_str!("../tsvector/hunspell_sample_long.affix"),
    ),
    (
        "hunspell_sample_num",
        include_str!("../tsvector/hunspell_sample_num.affix"),
    ),
    (
        "hunspell_sample",
        include_str!("../tsvector/hunspell_sample.affix"),
    ),
];
const THESAURI: &[(&str, &str)] = &[(
    "thesaurus_sample",
    include_str!("../tsvector/thesaurus_sample.ths"),
)];
const SYNONYMS: &[(&str, &str)] = &[(
    "synonym_sample",
    include_str!("../tsvector/synonym_sample.syn"),
)];
const STOP_WORDS: &[(&str, &str)] = &[("english", include_str!("../tsvector/english.stop"))];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registry {
    entries: BTreeMap<String, Entry>,
    next: u32,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    oid: u32,
    template: i64,
    options: Vec<(String, String)>,
}

fn installed(name: &str) -> bool {
    catalog_links::bootstrap("pg_ts_dict")
        .rows
        .iter()
        .any(|r| matches!(&r[1], Value::Text(n) if n==name))
}

fn check(template: i64, options: &[(String, String)]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for (key, value) in options {
        let resources = match (template, key.as_str()) {
            (3730, "synonyms") => SYNONYMS,
            (3730, "casesensitive") => {
                sensitive(value)?;
                if !seen.insert(key.as_str()) {
                    return Err(SqlError::new("22023", "duplicate dictionary parameter"));
                }
                continue;
            }
            (3742, "dictfile") => THESAURI,
            (3742, "dictionary") => &[("english_stem", "english")],
            (3733, "dictfile") => DICTS,
            (3733, "afffile") => AFFIXES,
            (3727 | 3733, "stopwords") => STOP_WORDS,
            (3733, _) => {
                return Err(SqlError::new(
                    "22023",
                    format!("unrecognized Ispell parameter: \"{key}\""),
                ));
            }
            _ => {
                return Err(SqlError::new(
                    "22023",
                    format!("unrecognized dictionary parameter: \"{key}\""),
                ));
            }
        };
        if !seen.insert(key.as_str()) {
            return Err(SqlError::new("22023", "duplicate dictionary parameter"));
        }
        if !resources
            .iter()
            .any(|(n, data)| *n == value && !data.is_empty())
        {
            return Err(SqlError::new(
                "F0000",
                format!("text search resource \"{value}\" is not installed"),
            ));
        }
    }
    if template == 3730 && !seen.contains("synonyms") {
        return Err(SqlError::new("22023", "missing Synonyms parameter"));
    }
    if template == 3742 && !(seen.contains("dictionary") && seen.contains("dictfile")) {
        return Err(SqlError::new(
            "22023",
            "thesaurus requires DictFile and Dictionary",
        ));
    }
    if template == 3733 && !(seen.contains("dictfile") && seen.contains("afffile")) {
        return Err(SqlError::new(
            "22023",
            "Ispell dictionary requires DictFile and AffFile",
        ));
    }
    if template == 3733 {
        spelling::lookup(options)?;
    }
    Ok(())
}

impl Registry {
    pub(super) fn empty(&self) -> bool {
        self.next == 0 && self.entries.is_empty()
    }
    pub(super) fn size(&self) -> usize {
        self.entries.len() * 512
    }
    pub(super) fn validate(&self) -> Result<()> {
        let mut ids = BTreeSet::new();
        if self.next > u32::MAX - BASE
            || self.entries.len() > 256
            || self.entries.iter().any(|(n, d)| {
                n.is_empty()
                    || n.len() > 63
                    || n.contains('\0')
                    || installed(n)
                    || d.oid < BASE
                    || d.oid - BASE >= self.next
                    || !ids.insert(d.oid)
                    || !matches!(d.template, 3727 | 3730 | 3733 | 3742)
                    || check(d.template, &d.options).is_err()
            })
        {
            return Err(SqlError::new(
                "XX001",
                "invalid text search dictionary registry",
            ));
        }
        Ok(())
    }
    pub(super) fn create(
        &mut self,
        name: RelationName,
        mut options: Vec<(String, String)>,
        path: SearchPath,
    ) -> Result<()> {
        name.require_public_write()?;
        if !path.public_visible(name.schema.as_deref()) || installed(&name.name) {
            return Err(SqlError::new(
                "0A000",
                "unsupported text search dictionary namespace or shadowing",
            ));
        }
        let i = options
            .iter()
            .position(|(k, _)| k == "template")
            .ok_or_else(|| SqlError::new("42P17", "text search template is required"))?;
        let template = options.remove(i).1;
        let template = catalog_links::bootstrap("pg_ts_template")
            .rows
            .iter()
            .find_map(|r| match &r[..] {
                [Value::Integer(id), Value::Text(n), ..] if n == &template => Some(*id),
                _ => None,
            })
            .ok_or_else(|| {
                SqlError::new(
                    "42704",
                    format!("text search template \"{template}\" does not exist"),
                )
            })?;
        if !matches!(template, 3727 | 3730 | 3733 | 3742) {
            return Err(SqlError::new("0A000", "unsupported dictionary template"));
        }
        check(template, &options)?;
        if self.entries.contains_key(&name.name) {
            return Err(SqlError::new(
                "23505",
                "duplicate key value violates unique constraint \"pg_ts_dict_dictname_index\"",
            ));
        }
        if self.next >= u32::MAX - BASE || self.entries.len() >= 256 {
            return Err(limit("too many dictionaries"));
        }
        self.entries.insert(
            name.name,
            Entry {
                oid: BASE + self.next,
                template,
                options,
            },
        );
        self.next += 1;
        Ok(())
    }
    pub(super) fn alter(
        &mut self,
        name: RelationName,
        options: Vec<(String, String)>,
        path: SearchPath,
    ) -> Result<()> {
        name.require_public_write()?;
        let d = self
            .entries
            .get_mut(&name.name)
            .filter(|_| path.public_visible(name.schema.as_deref()))
            .ok_or_else(|| {
                SqlError::new(
                    "42704",
                    format!("text search dictionary \"{name}\" does not exist"),
                )
            })?;
        if d.template != 3730 || options.iter().any(|(k, _)| k != "casesensitive") {
            return Err(SqlError::new("0A000", "unsupported dictionary alteration"));
        }
        let mut changed = d.options.clone();
        changed.retain(|(k, _)| k != "casesensitive");
        changed.extend(options);
        check(d.template, &changed)?;
        d.options = changed;
        Ok(())
    }
    pub(super) fn drop_dictionary(&mut self, name: &RelationName, path: SearchPath) -> bool {
        path.public_visible(name.schema.as_deref()) && self.entries.remove(&name.name).is_some()
    }
    pub(super) fn table(&self) -> Table {
        let mut t = catalog_links::bootstrap("pg_ts_dict").clone();
        if self.entries.is_empty() {
            return t;
        }
        let mut rows = t.rows.to_vec();
        for (name, d) in &self.entries {
            let options = if d.options.is_empty() {
                Value::Null
            } else {
                Value::Text(
                    d.options
                        .iter()
                        .map(|(k, v)| {
                            if k == "casesensitive" && matches!(v.as_str(), "0" | "1") {
                                format!("{k} = {v}")
                            } else {
                                format!("{k} = '{v}'")
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                )
            };
            rows.push(vec![
                Value::Integer(d.oid.into()),
                Value::Text(name.clone()),
                Value::Integer(2200),
                Value::Integer(10),
                Value::Integer(d.template),
                options,
            ])
        }
        t.rows = rows.into();
        t
    }
}

impl currtid::Resolver<'_> {
    pub(in crate::sql) fn lexize(
        self,
        identifier: &str,
        word: &str,
        path: SearchPath,
    ) -> Result<Option<Vec<String>>> {
        use crate::sql::tsvector::search::simple_lexemes;
        let parts = crate::sql::regproc::identifiers(identifier)?;
        let missing = || {
            SqlError::new(
                "42704",
                format!("text search dictionary \"{identifier}\" does not exist"),
            )
        };
        let (schema, name) = match parts.as_slice() {
            [n] => (None, n),
            [s, n] => (Some(s.as_str()), n),
            _ => return Err(missing()),
        };
        if matches!(schema, None | Some("pg_catalog")) {
            match name.as_str() {
                "simple" => return Ok(Some(simple_lexemes(word, false, false))),
                "english_stem" => return Ok(Some(simple_lexemes(word, true, true))),
                _ => (),
            }
        }
        if !path.public_visible(schema) {
            return Err(missing());
        }
        let entry = self
            .0
            .search
            .dictionaries
            .entries
            .get(name)
            .ok_or_else(missing)?;
        match entry.template {
            3742 => Ok(entry.thesaurus(&[word])?.map(|(_, words)| words)),
            3730 => Ok(entry.synonym(word)?.map(|(s, _)| vec![s])),
            3733 => {
                let mut words = spelling::lookup(&entry.options)?.normalize(word)?;
                if words.is_empty() {
                    return Ok(None);
                }
                if entry.options.iter().any(|(k, _)| k == "stopwords") {
                    words.retain(|w| !simple_lexemes(w, true, false).is_empty());
                }
                Ok(Some(words))
            }
            3727 => Ok(Some(simple_lexemes(
                word,
                entry.options.iter().any(|(k, _)| k == "stopwords"),
                false,
            ))),
            _ => Err(SqlError::new("0A000", "unsupported dictionary template")),
        }
    }
}

fn sensitive(value: &str) -> Result<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "on" | "true" => Ok(true),
        "0" | "off" | "false" => Ok(false),
        _ => Err(SqlError::new(
            "42601",
            "casesensitive requires a Boolean value",
        )),
    }
}
impl Entry {
    fn option(&self, key: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    fn synonym(&self, word: &str) -> Result<Option<(String, bool)>> {
        let exact = self
            .option("casesensitive")
            .map(sensitive)
            .transpose()?
            .unwrap_or(false);
        let data = SYNONYMS
            .iter()
            .find(|(n, _)| Some(*n) == self.option("synonyms"))
            .ok_or_else(|| SqlError::new("F0000", "missing synonym resource"))?
            .1;
        for line in data.lines() {
            let mut fields = line.split_whitespace();
            if let (Some(from), Some(to)) = (fields.next(), fields.next())
                && (from == word || !exact && from.eq_ignore_ascii_case(word))
            {
                let text = to.trim_end_matches('*');
                return Ok(Some((
                    if exact {
                        text.to_string()
                    } else {
                        text.to_ascii_lowercase()
                    },
                    to.ends_with('*'),
                )));
            }
        }
        Ok(None)
    }
}

impl Entry {
    fn thesaurus(&self, tokens: &[&str]) -> Result<Option<(usize, Vec<String>)>> {
        use crate::sql::tsvector::search::simple_lexemes;
        let stem = |w: &str| simple_lexemes(w, true, true);
        let data = THESAURI
            .iter()
            .find(|(name, _)| Some(*name) == self.option("dictfile"))
            .ok_or_else(|| SqlError::new("F0000", "missing thesaurus resource"))?
            .1;
        let mut best = None;
        for line in data.lines() {
            let Some((from, to)) = line.split('#').next().unwrap_or_default().split_once(':')
            else {
                continue;
            };
            let size = from.split_whitespace().count();
            if size > tokens.len() || best.as_ref().is_some_and(|(n, _)| *n >= size) {
                continue;
            }
            if from.split_whitespace().zip(tokens).all(|(part, token)| {
                let norm = stem(token);
                if part == "?" {
                    norm.is_empty()
                } else {
                    norm == stem(part)
                }
            }) {
                let words = to
                    .split_whitespace()
                    .flat_map(|s| {
                        s.strip_prefix('*')
                            .map(|w| vec![w.to_owned()])
                            .unwrap_or_else(|| stem(s))
                    })
                    .collect();
                best = Some((size, words));
            }
        }
        Ok(best)
    }
}

use crate::sql::tsvector::search::{Position, simple_lexemes};
impl currtid::Resolver<'_> {
    pub(in crate::sql) fn recognize(
        self,
        ids: &[i64],
        words: &[&str],
    ) -> Result<(usize, Vec<Position>)> {
        let word = words[0];
        for &id in ids {
            if matches!(id, 3765 | 12377) {
                return Ok((
                    1,
                    vec![Position::single(simple_lexemes(
                        word,
                        id == 12377,
                        id == 12377,
                    ))],
                ));
            }
            let entry = self
                .0
                .search
                .dictionaries
                .entries
                .values()
                .find(|e| i64::from(e.oid) == id)
                .ok_or_else(|| SqlError::new("XX001", "invalid dictionary reference"))?;
            let stop = entry.option("stopwords").is_some();
            match entry.template {
                3727 => return Ok((1, vec![Position::single(simple_lexemes(word, stop, false))])),
                3730 => {
                    if let Some((replacement, prefix)) = entry.synonym(word)? {
                        return Ok((
                            1,
                            vec![Position {
                                prefix,
                                forms: vec![vec![replacement]],
                            }],
                        ));
                    }
                }
                3733 => {
                    let mut forms = spelling::lookup(&entry.options)?.variants(word)?;
                    if forms.is_empty() {
                        continue;
                    }
                    if stop {
                        for parts in &mut forms {
                            parts.retain(|s| !simple_lexemes(s, true, false).is_empty());
                        }
                        forms.retain(|v| !v.is_empty());
                    }
                    return Ok((
                        1,
                        vec![Position {
                            forms,
                            prefix: false,
                        }],
                    ));
                }
                3742 => {
                    if let Some((used, replacements)) = entry.thesaurus(words)? {
                        return Ok((
                            used,
                            replacements
                                .into_iter()
                                .map(|w| Position::single(vec![w]))
                                .collect(),
                        ));
                    }
                }
                _ => return Err(SqlError::new("0A000", "unsupported text search mapping")),
            }
        }
        Ok((1, vec![]))
    }
}
