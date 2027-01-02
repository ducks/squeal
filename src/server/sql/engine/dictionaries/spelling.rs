//! Compile the finite set of installed spelling resources once per pair.
use super::{AFFIXES, DICTS};
use crate::sql::{SqlError, types::Result};
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

type Pair = (&'static str, &'static str);
static BOOKS: LazyLock<BTreeMap<Pair, Result<Book>>> = LazyLock::new(|| {
    let mut books = BTreeMap::new();
    for &(dictionary, entries) in DICTS {
        for &(affix, rules) in AFFIXES {
            books.insert((dictionary, affix), Book::compile(entries, rules));
        }
    }
    books
});

pub(super) fn lookup(options: &[(String, String)]) -> Result<&'static Book> {
    let find = |key: &str| {
        options
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .ok_or_else(invalid)
    };
    let pair = (find("dictfile")?, find("afffile")?);
    BOOKS
        .iter()
        .find(|(p, _)| **p == pair)
        .ok_or_else(invalid)?
        .1
        .as_ref()
        .map_err(Clone::clone)
}

fn invalid() -> SqlError {
    SqlError::new("F0000", "invalid spelling resource")
}

#[derive(Default)]
struct Grammar {
    prefixes: Vec<Rule>,
    suffixes: Vec<Rule>,
    compounds: BTreeMap<String, u8>,
}

struct Rule {
    flag: String,
    cross: bool,
    compound_only: bool,
    strip: String,
    add: String,
    condition: Regex,
}

impl Rule {
    fn new(
        prefix: bool,
        flag: &str,
        cross: bool,
        only: bool,
        strip: &str,
        add: &str,
        condition: &str,
    ) -> Result<Self> {
        let pattern = if prefix {
            format!("^{condition}")
        } else {
            format!("{condition}$")
        };
        Ok(Self {
            flag: flag.to_string(),
            cross,
            compound_only: only,
            strip: strip.to_ascii_lowercase(),
            add: add.to_ascii_lowercase(),
            condition: Regex::new(&pattern.to_ascii_lowercase()).map_err(|_| invalid())?,
        })
    }
    fn prefix(&self, stem: &str) -> Option<String> {
        let rest = stem.strip_prefix(&self.strip)?;
        self.condition
            .is_match(stem)
            .then(|| format!("{}{rest}", self.add))
    }
    fn suffix(&self, stem: &str) -> Option<String> {
        let rest = stem.strip_suffix(&self.strip)?;
        self.condition
            .is_match(stem)
            .then(|| format!("{rest}{}", self.add))
    }
}

impl Grammar {
    fn parse(text: &str) -> Result<Self> {
        let mut g = Self::default();
        let mut prefix = false;
        let mut current = "";
        for line in text.lines() {
            let fields = line
                .split('#')
                .next()
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>();
            match fields.as_slice() {
                [] => (),
                ["compoundwords", "controlled", flag] => {
                    g.compounds.insert(flag.to_string(), 7);
                }
                ["prefixes"] => prefix = true,
                ["suffixes"] => prefix = false,
                ["flag", f] => current = f.strip_suffix(':').ok_or_else(invalid)?,
                [condition, ">", change] => {
                    let (strip, add) = change
                        .strip_prefix('-')
                        .and_then(|x| x.split_once(','))
                        .unwrap_or(("", change));
                    let flag = current.trim_start_matches(['*', '~']).replace("\\\\", "\\");
                    let rule = Rule::new(
                        prefix,
                        &flag,
                        current.contains('*'),
                        current.contains('~'),
                        strip,
                        add,
                        condition,
                    )?;
                    if prefix {
                        g.prefixes.push(rule);
                    } else {
                        g.suffixes.push(rule);
                    }
                }
                _ => return Err(invalid()),
            }
        }
        g.suffixes.sort_by_key(|r| r.add.len());
        Ok(g)
    }
    fn flags(&self, flags: &str) -> Result<Vec<String>> {
        Ok(flags.chars().map(|c| c.to_string()).collect())
    }
}

#[derive(Default)]
pub(super) struct Book {
    forms: BTreeMap<String, Vec<String>>,
    parts: BTreeMap<String, Vec<(String, u8)>>,
}

impl Book {
    fn compile(entries: &str, affixes: &str) -> Result<Self> {
        let g = Grammar::parse(affixes)?;
        let mut roots: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for line in entries.lines().filter(|l| !l.trim().is_empty()) {
            let (base, flags) = line.split_once('/').unwrap_or((line, ""));
            roots.entry(base).or_default().extend(g.flags(flags)?);
        }
        let mut book = Book::default();
        for (&stem, flags) in &roots {
            let mask = flags
                .iter()
                .filter_map(|f| g.compounds.get(f))
                .fold(0, |a, b| a | b);
            book.add(stem.to_owned(), stem, false, mask);
        }
        for prefix in &g.prefixes {
            for (&stem, flags) in &roots {
                if flags.contains(&prefix.flag)
                    && let Some(word) = prefix.prefix(stem)
                {
                    book.add(word, stem, prefix.compound_only, 0);
                }
            }
        }
        for suffix in &g.suffixes {
            for (&stem, flags) in &roots {
                if flags.contains(&suffix.flag)
                    && let Some(word) = suffix.suffix(stem)
                {
                    let mask = flags
                        .iter()
                        .filter_map(|f| g.compounds.get(f))
                        .fold(0, |a, b| a | b);
                    book.add(
                        word,
                        stem,
                        suffix.compound_only,
                        if suffix.compound_only { mask } else { mask & 4 },
                    );
                }
            }
            for prefix in &g.prefixes {
                for (&stem, flags) in &roots {
                    if (prefix.cross && suffix.cross || flags.contains(&prefix.flag))
                        && let Some(prefixed) = prefix.prefix(stem)
                        && let Some(word) = suffix.suffix(&prefixed)
                    {
                        book.add(word, stem, prefix.compound_only || suffix.compound_only, 0);
                    }
                }
            }
        }
        Ok(book)
    }
    fn add(&mut self, word: String, stem: &str, only: bool, mask: u8) {
        if mask != 0 {
            let entries = self.parts.entry(word.clone()).or_default();
            if entries.last().is_none_or(|(s, _)| s != stem) {
                entries.push((stem.into(), mask));
            }
        }
        if !only {
            let forms = self.forms.entry(word).or_default();
            if forms.last().is_none_or(|s| s != stem) {
                forms.push(stem.to_string());
            }
        }
    }
    pub(super) fn normalize(&self, word: &str) -> Result<Vec<String>> {
        let key = word.to_ascii_lowercase();
        Ok(self.forms.get(&key).cloned().unwrap_or_default())
    }
}
