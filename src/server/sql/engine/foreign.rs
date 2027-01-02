use super::*;
use crate::sql::parser::administration::Foreign;

// No handler is installed. Keep descriptors outside the heap registry so
// local scans and writes cannot accidentally treat a foreign table as empty.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registry {
    wrappers: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    validators: BTreeSet<String>,
    servers: BTreeMap<String, String>,
    pub(super) tables: BTreeMap<String, Definition>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    server: String,
    pub(super) columns: Vec<Column>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) descriptor: Option<Box<Table>>,
}

fn valid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 63 && !s.contains('\0')
}

impl Registry {
    pub(super) fn empty(&self) -> bool {
        self.wrappers.is_empty() && self.servers.is_empty() && self.tables.is_empty()
    }
    pub(super) fn bytes(&self) -> usize {
        // Names are bounded to 63 bytes. Include tree and descriptor overhead.
        self.tables
            .values()
            .filter_map(|def| def.descriptor.as_deref())
            .map(|t| t.metadata_bytes() + size_of::<Table>())
            .sum::<usize>()
            + 384
                * (self.validators.len()
                    + self.wrappers.len()
                    + self.servers.len()
                    + self.tables.len())
            + self
                .tables
                .values()
                .flat_map(|t| &t.columns)
                .map(not_null::column_bytes)
                .sum::<usize>()
    }
    pub(super) fn validate(&self) -> Result<()> {
        if !self.validators.is_subset(&self.wrappers)
            || self.wrappers.len() > MAX_RELATIONS
            || self.servers.len() > MAX_RELATIONS
            || self.wrappers.iter().any(|s| !valid(s))
            || self
                .servers
                .iter()
                .any(|(s, w)| !valid(s) || !self.wrappers.contains(w))
        {
            return Err(limit("invalid foreign server catalog"));
        }
        for (name, def) in &self.tables {
            if !valid(name)
                || system_catalogs::is_reserved(name)
                || scoped::unpack(name).is_some()
                || !self.servers.contains_key(&def.server)
                || def.columns.len() > MAX_COLUMNS
            {
                return Err(limit("invalid foreign table descriptor"));
            }
            if let Some(t) = &def.descriptor {
                t.validate_not_null_names()?;
                t.validate_dropped()?;
                if !t.rows.is_empty()
                    || !t.dropped_slots.is_empty()
                    || t.columns.len() != def.columns.len()
                    || t.columns
                        .iter()
                        .zip(&def.columns)
                        .any(|(a, b)| a.name != b.name || a.ty != b.ty)
                    || t.index_names().next().is_some()
                    || t.defaults.keys().any(|&slot| slot >= t.columns.len())
                {
                    return Err(limit("invalid foreign LIKE descriptor"));
                }
            }
            let mut names = BTreeSet::new();
            for c in &def.columns {
                if c.qualifier.as_deref() != Some(name)
                    || !valid(&c.name)
                    || !names.insert(&c.name)
                    || !matches!(
                        c.ty,
                        Type::Int2
                            | Type::Int4
                            | Type::Int8
                            | Type::Bool
                            | Type::Text
                            | Type::Varchar(_)
                            | Type::Uuid
                            | Type::Date
                    )
                {
                    return Err(limit("invalid foreign column"));
                }
            }
        }
        Ok(())
    }
    pub(super) fn missing_handler(&self, name: &str) -> Option<SqlError> {
        let def = self.tables.get(name)?;
        let wrapper = self.servers.get(&def.server)?;
        Some(SqlError::new(
            "55000",
            format!("foreign-data wrapper \"{wrapper}\" has no handler"),
        ))
    }
}

fn cascade_notice(dropped: Vec<String>, notices: &mut Vec<crate::sql::Notice>) {
    if dropped.is_empty() {
        return;
    }
    let detail = dropped
        .iter()
        .map(|item| format!("drop cascades to {item}"))
        .collect::<Vec<_>>()
        .join("\n");
    notices.push(if dropped.len() == 1 {
        SqlError::new("00000", detail)
    } else {
        SqlError::new(
            "00000",
            format!("drop cascades to {} other objects", dropped.len()),
        )
        .detail(detail)
    });
}

fn dependent(object: String, edges: Vec<String>) -> Result<()> {
    if edges.is_empty() {
        return Ok(());
    }
    Err(SqlError::new(
        "2BP01",
        format!("cannot drop {object} because other objects depend on it"),
    )
    .detail(edges.join("\n"))
    .hint("Use DROP ... CASCADE to drop the dependent objects too."))
}

impl Catalog {
    // Inspect declarative metadata without exposing foreign tables to heap scans.
    pub(super) fn descriptors(&self) -> impl Iterator<Item = (&String, &Table)> {
        self.tables.iter().chain(
            self.foreign
                .tables
                .iter()
                .filter_map(|(name, d)| Some((name, d.descriptor.as_deref()?))),
        )
    }

    pub(super) fn descriptor(&self, name: &str) -> Option<&Table> {
        self.tables
            .get(name)
            .or_else(|| self.foreign.tables.get(name)?.descriptor.as_deref())
    }
    pub(in crate::sql) fn is_foreign_table(&self, name: &str) -> bool {
        self.foreign.tables.contains_key(name)
    }
    fn cascade_server(
        &mut self,
        server: &str,
        context: EvaluationContext,
        dropped: &mut Vec<String>,
    ) -> Result<()> {
        if self.foreign.servers.remove(server).is_none() {
            return Err(SqlError::new(
                "42704",
                format!("server \"{server}\" does not exist"),
            ));
        }
        let tables = self
            .foreign
            .tables
            .iter()
            .filter(|(_, def)| def.server == server)
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>();
        for name in tables {
            dropped.push(format!("foreign table {name}"));
            let table = RelationName::new(Some("public".into()), name);
            self.foreign_command(Foreign::DropTable(table), context, &mut vec![])?;
        }
        Ok(())
    }

    pub(super) fn foreign_command(
        &mut self,
        cmd: Foreign,
        context: EvaluationContext,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<&'static str> {
        use Foreign::*;
        let path = context.search_path;
        let missing_server =
            |s: &str| SqlError::new("42704", format!("server \"{s}\" does not exist"));
        let missing_wrapper = |w: &str| {
            SqlError::new(
                "42704",
                format!("foreign-data wrapper \"{w}\" does not exist"),
            )
        };
        let table_edges = |s: &str| {
            self.foreign
                .tables
                .iter()
                .filter(|(_, def)| def.server == s)
                .map(|(t, _)| format!("foreign table {t} depends on server {s}"))
                .collect::<Vec<_>>()
        };
        match cmd {
            DefaultPartition(name, parent, server) => {
                require_writable_with_path(&name, path, "foreign table")?;
                table_with_path(self, &parent, path)?;
                if !self.partitioned(&parent.name) {
                    return Err(SqlError::new(
                        "42P17",
                        format!(r#""{}" is not partitioned"#, parent.name),
                    ));
                }
                if !self.foreign.servers.contains_key(&server) {
                    return Err(missing_server(&server));
                }
                Err(SqlError::new("0A000", "foreign partitions are unsupported"))
            }
            Wrapper(w, validated) => {
                if !self.foreign.wrappers.insert(w.clone()) {
                    return Err(SqlError::new(
                        "42710",
                        format!("foreign-data wrapper \"{w}\" already exists"),
                    ));
                }
                // The built-in validator accepts empty option sets. Nonempty
                // options are rejected by the grammar for every object here.
                if validated {
                    self.foreign.validators.insert(w);
                }
                Ok("CREATE FOREIGN DATA WRAPPER")
            }
            Server(s, w) => {
                if !self.foreign.wrappers.contains(&w) {
                    return Err(missing_wrapper(&w));
                }
                if self.foreign.servers.contains_key(&s) {
                    return Err(SqlError::new(
                        "42710",
                        format!("server \"{s}\" already exists"),
                    ));
                }
                self.foreign.servers.insert(s, w);
                Ok("CREATE SERVER")
            }
            Like(name, clause, server) => {
                if !self.foreign.servers.contains_key(&server) {
                    return Err(missing_server(&server));
                }
                // The caller stages administration in a private catalog. Expand
                // LIKE there, then detach the rowless descriptor before publish.
                let options = crate::sql::parser::CreateOptions {
                    like: vec![*clause],
                    ..Default::default()
                };
                execute_with_context(
                    Statement::Create(name.clone(), vec![], vec![], Box::new(options)),
                    self,
                    context,
                )?;
                let descriptor = self
                    .tables
                    .remove(&name.name)
                    .ok_or_else(|| limit("missing LIKE descriptor"))?;
                if descriptor
                    .defaults
                    .values()
                    .any(|d| d.sequence_id().is_some())
                {
                    return Err(SqlError::new(
                        "0A000",
                        "foreign sequence defaults are unsupported",
                    ));
                }
                let columns = descriptor.columns.clone();
                self.foreign.tables.insert(
                    name.name,
                    Definition {
                        server,
                        columns,
                        descriptor: Some(Box::new(descriptor)),
                    },
                );
                self.column_catalogs = Default::default();
                Ok("CREATE FOREIGN TABLE")
            }
            Table(name, cols, server) => {
                require_writable_with_path(&name, path, "foreign table")?;
                if !self.foreign.servers.contains_key(&server) {
                    return Err(missing_server(&server));
                }
                let name = name.name;
                if self.relation_oids.contains_key(&name) {
                    return Err(SqlError::new(
                        "42P07",
                        format!("relation \"{name}\" already exists"),
                    ));
                }
                if self.enum_types().resolve(Some("public"), &name).is_some() {
                    return Err(SqlError::new(
                        "42710",
                        format!("type \"{name}\" already exists"),
                    ));
                }
                let mut names = BTreeSet::new();
                let mut columns = Vec::new();
                for (col, ty) in cols {
                    if !names.insert(col.clone()) {
                        return Err(SqlError::new(
                            "42701",
                            format!("column \"{col}\" specified more than once"),
                        ));
                    }
                    if matches!(
                        col.as_str(),
                        "ctid" | "xmin" | "xmax" | "cmin" | "cmax" | "tableoid"
                    ) {
                        return Err(SqlError::new(
                            "42701",
                            format!("column name \"{col}\" conflicts with a system column name"),
                        ));
                    }
                    columns.push(Column {
                        qualifier: Some(name.clone()),
                        name: col,
                        ty,
                    });
                }
                let oid = self.reserve_relation_oid()?;
                self.relation_oids.insert(name.clone(), oid);
                self.foreign.tables.insert(
                    name,
                    Definition {
                        server,
                        columns,
                        descriptor: None,
                    },
                );
                Ok("CREATE FOREIGN TABLE")
            }
            DropTable(name) => {
                require_writable_with_path(&name, path, "foreign table")?;
                let name = name.name;
                if self.foreign.tables.remove(&name).is_none() {
                    if self.relation_oids.contains_key(&name) {
                        return Err(SqlError::new(
                            "42809",
                            format!("\"{name}\" is not a foreign table"),
                        ));
                    }
                    return Err(SqlError::new(
                        "42P01",
                        format!("foreign table \"{name}\" does not exist"),
                    ));
                }
                let oid = self
                    .relation_oids
                    .remove(&name)
                    .ok_or_else(|| limit("missing foreign table identity"))?;
                self.statistics.retain(|_, entry| entry.table != oid);
                self.namespaces.acls.remove(oid);
                self.relation_comments.remove(&oid);
                self.description_catalog.take();
                Ok("DROP FOREIGN TABLE")
            }
            DropServer(s, true) => {
                let mut dropped = vec![];
                self.cascade_server(&s, context, &mut dropped)?;
                cascade_notice(dropped, notices);
                Ok("DROP SERVER")
            }
            DropServer(s, false) => {
                dependent(format!("server {s}"), table_edges(&s))?;
                self.foreign
                    .servers
                    .remove(&s)
                    .ok_or_else(|| missing_server(&s))?;
                Ok("DROP SERVER")
            }
            DropWrapper(w, true) => {
                if !self.foreign.wrappers.remove(&w) {
                    return Err(missing_wrapper(&w));
                }
                let servers = self
                    .foreign
                    .servers
                    .iter()
                    .filter(|(_, wrapper)| **wrapper == w)
                    .map(|(s, _)| s.clone())
                    .collect::<Vec<_>>();
                let mut dropped = vec![];
                for s in servers {
                    dropped.push(format!("server {s}"));
                    self.cascade_server(&s, context, &mut dropped)?;
                }
                cascade_notice(dropped, notices);
                self.foreign.validators.remove(&w);
                Ok("DROP FOREIGN DATA WRAPPER")
            }
            DropWrapper(w, false) => {
                let mut edges = Vec::new();
                for (s, wrapper) in &self.foreign.servers {
                    if wrapper == &w {
                        edges.push(format!("server {s} depends on foreign-data wrapper {w}"));
                        edges.extend(table_edges(s));
                    }
                }
                dependent(format!("foreign-data wrapper {w}"), edges)?;
                if !self.foreign.wrappers.remove(&w) {
                    return Err(missing_wrapper(&w));
                }
                self.foreign.validators.remove(&w);
                Ok("DROP FOREIGN DATA WRAPPER")
            }
        }
    }
}

// Wrappers and servers are stored by name. Assign distinct snapshot-local
// identifiers in key order and use the same maps at both ends of each link.
impl Registry {
    pub(super) fn table(&self, c: &Catalog, name: &str) -> Table {
        use Type::{Name, Oid};
        use Value::{Integer as I, Text as S};
        let wrappers = self
            .wrappers
            .iter()
            .enumerate()
            .map(|(i, k)| (k, 16384 + i as i64))
            .collect::<BTreeMap<_, _>>();
        let servers = self
            .servers
            .keys()
            .enumerate()
            .map(|(i, k)| (k, 16384 + i as i64))
            .collect::<BTreeMap<_, _>>();
        match name {
            "pg_foreign_data_wrapper" => column_catalogs::relation(
                name,
                &[
                    ("oid", Oid),
                    ("fdwname", Name),
                    ("fdwowner", Oid),
                    ("fdwhandler", Oid),
                    ("fdwvalidator", Oid),
                ],
                wrappers
                    .iter()
                    .map(|(&k, &id)| {
                        vec![
                            I(id),
                            S(k.clone()),
                            I(10),
                            I(0),
                            I(if self.validators.contains(k) { 2316 } else { 0 }),
                        ]
                    })
                    .collect(),
            ),
            "pg_foreign_server" => column_catalogs::relation(
                name,
                &[
                    ("oid", Oid),
                    ("srvname", Name),
                    ("srvowner", Oid),
                    ("srvfdw", Oid),
                ],
                self.servers
                    .iter()
                    .map(|(k, w)| vec![I(servers[k]), S(k.clone()), I(10), I(wrappers[w])])
                    .collect(),
            ),
            "pg_foreign_table" => column_catalogs::relation(
                name,
                &[
                    ("ftrelid", Oid),
                    ("ftserver", Oid),
                    ("ftoptions", Type::Array(crate::sql::array::Element::Text)),
                ],
                self.tables
                    .iter()
                    .map(|(k, t)| {
                        vec![
                            I(c.relation_oids[k].into()),
                            I(servers[&t.server]),
                            Value::Null,
                        ]
                    })
                    .collect(),
            ),
            _ => unreachable!(),
        }
    }
}
