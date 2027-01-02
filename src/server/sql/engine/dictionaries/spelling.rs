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
    long: bool,
    numeric: bool,
    aliases: Vec<String>,
    only: Option<String>,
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
        let mut cross = false;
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
                ["FLAG", "num"] => g.numeric = true,
                ["FLAG", "long"] => g.long = true,
                ["AF", value] => {
                    if g.aliases.is_empty() {
                        value.parse::<u16>().map_err(|_| invalid())?;
                        g.aliases.push(String::new());
                    } else {
                        g.aliases.push(value.to_string());
                    }
                }
                ["COMPOUNDFLAG", flag] => {
                    g.compounds.insert(flag.to_string(), 7);
                }
                ["COMPOUNDBEGIN", flag] => {
                    g.compounds.insert(flag.to_string(), 1);
                }
                ["COMPOUNDMIDDLE", flag] => {
                    g.compounds.insert(flag.to_string(), 2);
                }
                ["COMPOUNDEND", flag] => {
                    g.compounds.insert(flag.to_string(), 4);
                }
                ["COMPOUNDPERMITFLAG", flag] => {
                    g.compounds.insert(flag.to_string(), 0);
                }
                ["ONLYINCOMPOUND", flag] => g.only = Some(flag.to_string()),
                [side @ ("PFX" | "SFX"), flag, mode @ ("Y" | "N"), count] => {
                    count.parse::<u16>().map_err(|_| invalid())?;
                    prefix = *side == "PFX";
                    current = flag;
                    cross = *mode == "Y";
                }
                [side @ ("PFX" | "SFX"), flag, strip, replace, condition] => {
                    if (*side == "PFX") != prefix || current != *flag {
                        return Err(invalid());
                    }
                    let (add, flags) = replace.split_once('/').unwrap_or((replace, ""));
                    let only = g.flags(flags)?.iter().any(|f| Some(f) == g.only.as_ref());
                    let rule = Rule::new(
                        prefix,
                        flag,
                        cross,
                        only,
                        if *strip == "0" { "" } else { strip },
                        if add == "0" { "" } else { add },
                        condition,
                    )?;
                    if prefix {
                        g.prefixes.push(rule);
                    } else {
                        g.suffixes.push(rule);
                    }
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
        if flags.is_empty() {
            return Ok(vec![]);
        }
        let raw = if self.aliases.is_empty() {
            flags
        } else {
            flags
                .parse::<usize>()
                .ok()
                .and_then(|i| self.aliases.get(i))
                .ok_or_else(|| SqlError::new("F0000", format!("invalid affix alias \"{flags}\"")))?
        };
        if self.numeric {
            return raw
                .split(',')
                .map(|v| {
                    v.parse::<u16>()
                        .map(|x| x.to_string())
                        .map_err(|_| SqlError::new("F0000", format!("invalid affix flag \"{v}\"")))
                })
                .collect();
        }
        if self.long {
            if !raw.is_ascii() || raw.len() % 2 != 0 {
                return Err(invalid());
            }
            return Ok(raw
                .as_bytes()
                .chunks_exact(2)
                .map(|p| std::str::from_utf8(p).unwrap().to_owned())
                .collect());
        }
        Ok(raw.chars().map(|c| c.to_string()).collect())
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
        let mut lines = entries
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>();
        if g.numeric {
            lines.sort_unstable();
        }
        for line in lines {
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
