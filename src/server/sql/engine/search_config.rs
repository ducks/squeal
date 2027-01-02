use super::*;
use crate::sql::{SearchPath, parser::administration::Mapping};

type Mappings = BTreeMap<i64, Vec<i64>>;
const TOKENS: &[&str] = &[
    "asciiword",
    "word",
    "numword",
    "email",
    "url",
    "host",
    "sfloat",
    "version",
    "hword_numpart",
    "hword_part",
    "hword_asciipart",
    "blank",
    "tag",
    "protocol",
    "numhword",
    "asciihword",
    "hword",
    "url_path",
    "file",
    "float",
    "int",
    "uint",
    "entity",
];

fn defaults(src: &str) -> Mappings {
    let mut map = Mappings::new();
    let base = installed(src);
    for row in catalog_links::bootstrap("pg_ts_config_map").rows.iter() {
        if let [
            Value::Integer(config),
            Value::Integer(token),
            _,
            Value::Integer(dict),
        ] = &row[..]
            && Some(*config) == base
        {
            map.entry(*token).or_default().push(*dict);
        }
    }
    map
}
fn token_ids(tokens: Vec<String>) -> Result<BTreeSet<i64>> {
    tokens
        .into_iter()
        .map(|name| {
            TOKENS
                .iter()
                .position(|n| *n == name)
                .map(|i| i as i64 + 1)
                .ok_or_else(|| {
                    SqlError::new("22023", format!("token type \"{name}\" does not exist"))
                })
        })
        .collect()
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registry {
    #[serde(default)]
    pub(super) dictionaries: super::dictionaries::Registry,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    mappings: BTreeMap<String, Mappings>,
    copies: BTreeMap<String, (u32, String)>,
    next: u32,
}

const BASE: u32 = 110_000_000;
fn installed(name: &str) -> Option<i64> {
    catalog_links::bootstrap("pg_ts_config")
        .rows
        .iter()
        .find_map(|row| match &row[..] {
            [Value::Integer(oid), Value::Text(n), ..] if n == name => Some(*oid),
            _ => None,
        })
}
impl Registry {
    pub(super) fn empty(&self) -> bool {
        self.next == 0 && self.copies.is_empty() && self.dictionaries.empty()
    }
    pub(super) fn size(&self) -> usize {
        self.copies.len() * 256
            + self.dictionaries.size()
            + self
                .mappings
                .values()
                .flat_map(|m| m.values())
                .map(|v| 64 + 8 * v.len())
                .sum::<usize>()
    }
    pub(super) fn validate(&self) -> Result<()> {
        self.dictionaries.validate()?;
        if !self.mappings.is_empty() {
            let valid = self
                .dictionaries
                .table()
                .rows
                .iter()
                .filter_map(|r| {
                    if let Value::Integer(id) = r[0] {
                        Some(id)
                    } else {
                        None
                    }
                })
                .collect::<BTreeSet<_>>();
            for (name, maps) in &self.mappings {
                if !self.copies.contains_key(name)
                    || maps.iter().any(|(k, ids)| {
                        !(1..=TOKENS.len() as i64).contains(k)
                            || ids.is_empty()
                            || ids.len() > 64
                            || ids.iter().any(|id| !valid.contains(id))
                    })
                {
                    return Err(SqlError::new(
                        "XX001",
                        "invalid text search configuration mapping",
                    ));
                }
            }
        }
        let mut ids = BTreeSet::new();
        if self.next > u32::MAX - BASE
            || self.copies.len() > 256
            || self.copies.iter().any(|(n, (id, src))| {
                n.is_empty()
                    || n.len() > 63
                    || n.contains('\0')
                    || installed(n).is_some()
                    || *id < BASE
                    || *id - BASE >= self.next
                    || !ids.insert(id)
                    || !matches!(src.as_str(), "simple" | "english")
            })
        {
            return Err(SqlError::new(
                "XX001",
                "invalid text search configuration registry",
            ));
        }
        Ok(())
    }
    pub(super) fn create(
        &mut self,
        name: RelationName,
        source: RelationName,
        path: SearchPath,
    ) -> Result<()> {
        name.require_public_write()?;
        if !path.public_visible(name.schema.as_deref()) || installed(&name.name).is_some() {
            return Err(SqlError::new(
                "0A000",
                "unsupported text search configuration namespace or shadowing",
            ));
        }
        if self.copies.contains_key(&name.name) {
            return Err(SqlError::new(
                "23505",
                "duplicate key value violates unique constraint \"pg_ts_config_cfgname_index\"",
            )
            .detail(format!(
                "Key (cfgname, cfgnamespace)=({}, 2200) already exists.",
                name.name
            )));
        }
        let origin = if matches!(source.schema.as_deref(), None | Some("pg_catalog"))
            && installed(&source.name).is_some()
        {
            if !matches!(source.name.as_str(), "simple" | "english") {
                return Err(SqlError::new("0A000", "unsupported source configuration"));
            }
            source.name
        } else if path.public_visible(source.schema.as_deref())
            && self.copies.contains_key(&source.name)
        {
            if let Some(maps) = self.mappings.get(&source.name) {
                self.mappings.insert(name.name.clone(), maps.clone());
            }
            self.copies[&source.name].1.clone()
        } else {
            return Err(SqlError::new(
                "42704",
                format!("text search configuration \"{source}\" does not exist"),
            ));
        };
        if self.next >= u32::MAX - BASE || self.copies.len() >= 256 {
            return Err(limit("too many text search configurations"));
        }
        self.copies.insert(name.name, (BASE + self.next, origin));
        self.next += 1;
        Ok(())
    }
    pub(super) fn drop_copy(&mut self, name: &RelationName, path: SearchPath) -> bool {
        if !path.public_visible(name.schema.as_deref()) {
            return false;
        }
        self.mappings.remove(&name.name);
        self.copies.remove(&name.name).is_some()
    }
    pub(super) fn table(&self, name: &str) -> Table {
        let mut table = catalog_links::bootstrap(name).clone();
        if self.copies.is_empty() {
            return table;
        }
        let mut rows = table.rows.to_vec();
        for (n, (id, src)) in &self.copies {
            let oid = Value::Integer((*id).into());
            if name == "pg_ts_config_map"
                && let Some(map) = self.mappings.get(n)
            {
                for (&token, dicts) in map {
                    for (i, &dict) in dicts.iter().enumerate() {
                        rows.push(vec![
                            oid.clone(),
                            Value::Integer(token),
                            Value::Integer(i as i64 + 1),
                            Value::Integer(dict),
                        ]);
                    }
                }
                continue;
            }
            let base = Value::Integer(installed(src).unwrap());
            for row in table.rows.iter().filter(|r| r[0] == base) {
                let mut copy = row.clone();
                copy[0] = oid.clone();
                if name == "pg_ts_config" {
                    copy[1] = Value::Text(n.clone());
                    copy[2] = Value::Integer(2200);
                    copy[3] = Value::Integer(10);
                }
                rows.push(copy)
            }
        }
        table.rows = rows.into();
        table
    }
}
impl<'a> currtid::Resolver<'a> {
    pub(in crate::sql) fn mappings(self, config: &str, path: SearchPath) -> Option<&'a Mappings> {
        if self.0.search.mappings.is_empty() {
            return None;
        }
        let parts = crate::sql::regproc::identifiers(config).ok()?;
        let name = match &parts[..] {
            [n] if path.public_visible(None) => n,
            [s, n] if s == "public" => n,
            _ => return None,
        };
        self.0.search.mappings.get(name)
    }
    pub(in crate::sql) fn configuration(self, config: String, path: SearchPath) -> String {
        if self.0.search.copies.is_empty() {
            return config;
        }
        if let Ok(parts) = crate::sql::regproc::identifiers(&config) {
            let name = match &parts[..] {
                [n] if path.public_visible(None) => n,
                [schema, n] if schema == "public" => n,
                _ => return config,
            };
            if let Some((_, origin)) = self.0.search.copies.get(name) {
                return origin.clone();
            }
        }
        config
    }
}

impl Registry {
    fn dictionary(&self, name: &RelationName, path: SearchPath) -> Result<i64> {
        self.dictionaries
            .table()
            .rows
            .iter()
            .find_map(|row| match &row[..] {
                [Value::Integer(id), Value::Text(n), Value::Integer(ns), ..]
                    if n == &name.name
                        && (if *ns == 2200 {
                            path.public_visible(name.schema.as_deref())
                        } else {
                            matches!(name.schema.as_deref(), None | Some("pg_catalog"))
                                && matches!(n.as_str(), "simple" | "english_stem")
                        }) =>
                {
                    Some(*id)
                }
                _ => None,
            })
            .ok_or_else(|| {
                SqlError::new(
                    "42704",
                    format!("text search dictionary \"{name}\" does not exist"),
                )
            })
    }
    pub(super) fn drop_dictionary(
        &mut self,
        name: &RelationName,
        path: SearchPath,
    ) -> Result<bool> {
        if path.public_visible(name.schema.as_deref())
            && let Ok(id) = self.dictionary(name, path)
            && self
                .mappings
                .values()
                .flat_map(|m| m.values())
                .any(|ids| ids.contains(&id))
        {
            return Err(SqlError::new(
                "2BP01",
                format!(
                    "cannot drop text search dictionary {name} because other objects depend on it"
                ),
            ));
        }
        Ok(self.dictionaries.drop_dictionary(name, path))
    }
    pub(super) fn alter(
        &mut self,
        name: RelationName,
        change: Mapping,
        path: SearchPath,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<()> {
        name.require_public_write()?;
        let (_, origin) = self
            .copies
            .get(&name.name)
            .filter(|_| path.public_visible(name.schema.as_deref()))
            .ok_or_else(|| {
                SqlError::new(
                    "42704",
                    format!("text search configuration \"{name}\" does not exist"),
                )
            })?;
        let mut map = self
            .mappings
            .get(&name.name)
            .cloned()
            .unwrap_or_else(|| defaults(origin));
        match change {
            Mapping::Set { tokens, names, add } => {
                if names.len() > 64 {
                    return Err(limit("too many dictionaries in mapping"));
                }
                let ids = names
                    .iter()
                    .map(|n| self.dictionary(n, path))
                    .collect::<Result<Vec<_>>>()?;
                for id in token_ids(tokens)? {
                    if add && map.contains_key(&id) {
                        return Err(SqlError::new(
                            "23505",
                            "duplicate key value violates unique constraint \"pg_ts_config_map_index\"",
                        ));
                    }
                    map.insert(id, ids.clone());
                }
            }
            Mapping::Drop { tokens, missing } => {
                for id in token_ids(tokens)? {
                    if map.remove(&id).is_none() {
                        let message = format!(
                            "mapping for token type \"{}\" does not exist",
                            TOKENS[id as usize - 1]
                        );
                        if !missing {
                            return Err(SqlError::new("42704", message));
                        }
                        notices.push(SqlError::new("00000", format!("{message}, skipping")));
                    }
                }
            }
            Mapping::Replace(from, to) => {
                let old = self.dictionary(&from, path)?;
                let new = self.dictionary(&to, path)?;
                for id in map.values_mut().flatten() {
                    if *id == old {
                        *id = new;
                    }
                }
            }
        }
        self.mappings.insert(name.name, map);
        Ok(())
    }
}
