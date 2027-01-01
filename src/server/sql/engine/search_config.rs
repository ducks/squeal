use super::*;
use crate::sql::SearchPath;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registry {
    #[serde(default)]
    pub(super) dictionaries: super::dictionaries::Registry,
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
        self.copies.len() * 256 + self.dictionaries.size()
    }
    pub(super) fn validate(&self) -> Result<()> {
        self.dictionaries.validate()?;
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
        path.public_visible(name.schema.as_deref()) && self.copies.remove(&name.name).is_some()
    }
    pub(super) fn table(&self, name: &str) -> Table {
        let mut table = catalog_links::bootstrap(name).clone();
        if self.copies.is_empty() {
            return table;
        }
        let mut rows = table.rows.to_vec();
        for (n, (id, src)) in &self.copies {
            let oid = Value::Integer((*id).into());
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
impl currtid::Resolver<'_> {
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
