use super::*;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spaces {
    next: u32,
    entries: BTreeMap<String, u32>,
}

const FIRST: u32 = 16384;

impl Default for Spaces {
    fn default() -> Self {
        Self {
            next: FIRST,
            entries: Default::default(),
        }
    }
}

fn missing(name: &str) -> SqlError {
    SqlError::new("42704", format!("tablespace \"{name}\" does not exist"))
}

impl Spaces {
    pub(super) fn empty(&self) -> bool {
        self.next == FIRST && self.entries.is_empty()
    }
    pub(super) fn bytes(&self) -> usize {
        self.entries.keys().map(|n| n.len() + 128).sum()
    }
    pub(super) fn contains(&self, oid: u32) -> bool {
        self.entries.values().any(|v| *v == oid)
    }
    pub(super) fn validate(&self) -> Result<()> {
        let mut ids = BTreeSet::new();
        if self.next < FIRST
            || self.entries.len() > 128
            || self.entries.iter().any(|(n, id)| {
                n.is_empty()
                    || n.len() > 63
                    || n.contains('\0')
                    || n.starts_with("pg_")
                    || !(FIRST..self.next).contains(id)
                    || !ids.insert(*id)
            })
        {
            return Err(limit("invalid stored tablespaces"));
        }
        Ok(())
    }
    pub(super) fn resolve(&self, name: Option<&str>) -> Result<Option<u32>> {
        match name {
            None | Some("pg_default") => Ok(None),
            Some("pg_global") => Err(SqlError::new("0A000", "shared tables are not supported")),
            Some(name) => self
                .entries
                .get(name)
                .copied()
                .map(Some)
                .ok_or_else(|| missing(name)),
        }
    }
    pub(super) fn create(&mut self, name: String, location: String, enabled: bool) -> Result<()> {
        if !location.is_empty() || !enabled {
            if !location.starts_with('/') {
                return Err(SqlError::new(
                    "42P17",
                    "tablespace location must be an absolute path",
                ));
            }
            return Err(SqlError::new(
                "0A000",
                "external tablespace directories are not supported",
            ));
        }
        if name.starts_with("pg_") {
            return Err(SqlError::new(
                "42939",
                format!("unacceptable tablespace name \"{name}\""),
            ));
        }
        if self.entries.contains_key(&name) {
            return Err(SqlError::new(
                "42710",
                format!("tablespace \"{name}\" already exists"),
            ));
        }
        let id = self.next;
        self.next = id
            .checked_add(1)
            .ok_or_else(|| limit("tablespace identity exhausted"))?;
        self.entries.insert(name, id);
        self.validate()
    }
    pub(super) fn drop_space(
        &mut self,
        name: &str,
        tables: &BTreeMap<String, Table>,
    ) -> Result<()> {
        if matches!(name, "pg_default" | "pg_global") {
            return Err(SqlError::new("42501", "cannot drop a built-in tablespace"));
        }
        let id = *self.entries.get(name).ok_or_else(|| missing(name))?;
        if tables.values().any(|t| t.tablespace == Some(id)) {
            return Err(SqlError::new(
                "55000",
                format!("tablespace \"{name}\" is not empty"),
            ));
        }
        self.entries.remove(name);
        Ok(())
    }
    pub(super) fn rows(&self) -> Vec<Vec<Value>> {
        let row = |id: u32, name: &str| vec![Value::Integer(id.into()), Value::Text(name.into())];
        [row(1663, "pg_default"), row(1664, "pg_global")]
            .into_iter()
            .chain(self.entries.iter().map(|(n, id)| row(*id, n)))
            .collect()
    }
}
