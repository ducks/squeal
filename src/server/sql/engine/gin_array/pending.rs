use super::*;

// Index tuples have an eight-byte header, MAXALIGN payload and a line
// pointer. Pending pages reserve the page header and GIN special space.
const CAPACITY: usize = 8192 - 24 - 8;

fn entry_bytes(key: &Key, multi: bool) -> usize {
    let prefix = if multi { 2 } else { 0 };
    let payload = match key {
        Key::Additional(_, key) => return entry_bytes(key, true),
        Key::Lexeme(word) => prefix + word.0.len() + if word.0.len() < 127 { 1 } else { 4 },
        Key::Integer(_) => prefix + 4,
        _ => prefix + 1,
    };
    4 + (8 + payload).next_multiple_of(8)
}
#[derive(Default)]
struct Pages {
    count: usize,
    free: usize,
}
impl Pages {
    fn push(&mut self, size: usize) {
        if size > self.free {
            let n = size.div_ceil(CAPACITY);
            self.count += n;
            self.free = n * CAPACITY;
        }
        self.free -= size;
    }
}

impl Definition {
    pub(in crate::sql::engine) fn set_options(
        &mut self,
        table: &Table,
        options: Vec<(String, String)>,
    ) -> Result<()> {
        if !matches!(table.columns[self.column].ty, Type::Array(_)) {
            return Err(SqlError::new(
                "0A000",
                "GIN storage options require array keys",
            ));
        }
        let mut seen = BTreeSet::new();
        for (name, val) in options {
            if !seen.insert(name.clone()) {
                return Err(SqlError::new(
                    "22023",
                    format!("parameter \"{name}\" specified more than once"),
                ));
            }
            let invalid = || {
                SqlError::new(
                    "22023",
                    format!("invalid value for option \"{name}\": {val}"),
                )
            };
            match name.as_str() {
                "fastupdate" => {
                    self.fastupdate = Some(match val.to_ascii_lowercase().as_str() {
                        "on" | "true" | "yes" | "1" => true,
                        "off" | "false" | "no" | "0" => false,
                        _ => return Err(invalid()),
                    })
                }
                "gin_pending_list_limit" => {
                    self.pending_limit = Some(
                        val.parse::<u32>()
                            .ok()
                            .filter(|n| (64..=2_147_483_647).contains(n))
                            .ok_or_else(invalid)?,
                    )
                }
                _ => {
                    return Err(SqlError::new(
                        "22023",
                        format!("unrecognized parameter \"{name}\""),
                    ));
                }
            }
        }
        Ok(())
    }
    pub(in crate::sql::engine) fn storage_options(&self) -> Vec<String> {
        let mut settings = Vec::new();
        if let Some(on) = self.fastupdate {
            settings.push(format!("fastupdate={}", if on { "on" } else { "off" }));
        }
        if let Some(n) = self.pending_limit {
            settings.push(format!("gin_pending_list_limit={n}"));
        }
        settings
    }
    pub(super) fn gin_suffix(&self) -> String {
        index_definition::render_options(&self.storage_options())
    }

    // Use one canonical posting vector for validation and WAL. The pending
    // queue identifies heap rows still awaiting merge into the search tree.
    fn weights(&self, additional: &[Posting], rows: usize) -> Vec<usize> {
        let mut sizes = vec![0; rows];
        for (key, row) in self.postings.iter().chain(additional) {
            sizes[*row] += entry_bytes(key, !self.additional.is_empty());
        }
        sizes
    }
    pub(super) fn stage_pending(
        &self,
        table: &Table,
        appended: usize,
        entries: &[Posting],
    ) -> Vec<u32> {
        if self.fastupdate == Some(false)
            || !matches!(table.columns[self.column].ty, Type::Array(_))
        {
            return self.pending.clone();
        }
        let first = table.rows.len();
        let weights = self.weights(entries, first + appended);
        let mut pages = Pages::default();
        let mut queue = self.pending.clone();
        for row in &queue {
            pages.push(weights[*row as usize]);
        }
        for (row, &size) in weights.iter().enumerate().skip(first) {
            queue.push(row as u32);
            pages.push(size);
            if pages.count * CAPACITY > self.pending_limit.unwrap_or(4096) as usize * 1024 {
                queue.clear();
                pages = Pages::default();
            }
        }
        queue
    }
    pub(in crate::sql::engine) fn flush(&mut self) -> i64 {
        if self.pending.is_empty() {
            return 0;
        }
        let len = self
            .postings
            .iter()
            .map(|(_, row)| row + 1)
            .max()
            .unwrap_or(0);
        let weights = self.weights(&[], len);
        let mut pages = Pages::default();
        for row in std::mem::take(&mut self.pending) {
            pages.push(weights[row as usize]);
        }
        pages.count as i64
    }
}

impl Catalog {
    pub(in crate::sql::engine) fn alter_gin(
        &mut self,
        name: RelationName,
        options: Vec<(String, String)>,
        context: EvaluationContext,
    ) -> Result<Output> {
        require_writable_with_path(&name, context.search_path, "index")?;
        for table in self.tables.values_mut() {
            if let Some(i) = table
                .gin_indexes
                .iter()
                .position(|idx| !idx.hash && idx.name == name.name)
            {
                let mut idx = table.gin_indexes[i].clone();
                idx.set_options(table, options)?;
                table.gin_indexes[i] = idx;
                self.column_catalogs = Default::default();
                return Ok(Output::command("ALTER INDEX"));
            }
        }
        Err(SqlError::new(
            "42P01",
            format!("relation \"{name}\" does not exist"),
        ))
    }
    pub(in crate::sql) fn clean_gin(&mut self, oid: u32, actor: Option<u32>) -> Result<(u32, i64)> {
        let name = self
            .relation_oids
            .iter()
            .find_map(|(name, id)| (*id == oid).then_some(name))
            .ok_or_else(|| {
                SqlError::new("42P01", format!("could not open relation with OID {oid}"))
            })?;
        if let Some(actor) = actor {
            self.check_relation_owner(actor, name, "index")?;
        }
        for (table_name, table) in &mut self.tables {
            if let Some(index) = table
                .gin_indexes
                .iter_mut()
                .find(|i| i.name == *name && !i.hash)
            {
                if !matches!(table.columns[index.column].ty, Type::Array(_)) {
                    return Err(SqlError::new(
                        "0A000",
                        "pending list cleanup requires array keys",
                    ));
                }
                return Ok((self.relation_oids[table_name], index.flush()));
            }
        }
        Err(SqlError::new(
            "42809",
            format!("relation \"{name}\" is not a GIN index"),
        ))
    }
}
