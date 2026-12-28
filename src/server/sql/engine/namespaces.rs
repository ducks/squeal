use super::*;
use std::collections::BTreeSet;

const FIRST_USER_OID: u64 = 16384;
const MAX_SCHEMAS: usize = 128;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Namespaces {
    version: u8,
    next_oid: u64,
    entries: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) scoped: BTreeMap<String, ScopedTable>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    public_privileges: BTreeMap<String, u8>,
    #[serde(default, skip_serializing_if = "super::privileges::Privileges::empty")]
    pub(super) acls: super::privileges::Privileges,
}

impl Default for Namespaces {
    fn default() -> Self {
        Self {
            version: 1,
            next_oid: FIRST_USER_OID,
            entries: BTreeMap::new(),
            scoped: BTreeMap::new(),
            public_privileges: BTreeMap::new(),
            acls: Default::default(),
        }
    }
}

impl Namespaces {
    pub(super) fn oid(&self, name: &str) -> Option<u32> {
        match name {
            "public" => Some(2200),
            "pg_catalog" => Some(11),
            "information_schema" => Some(self.entries.get(name).copied().unwrap_or(12423)),
            name => self.entries.get(name).copied(),
        }
    }
    pub(super) fn grants(&self) -> BTreeMap<String, u8> {
        let mut grants = BTreeMap::from([
            ("public".into(), 1),
            ("pg_catalog".into(), 1),
            ("information_schema".into(), 1),
        ]);
        for name in self.entries.keys() {
            grants.entry(name.clone()).or_insert(0);
        }
        grants.extend(self.public_privileges.clone());
        grants
    }

    pub(super) fn grant(&mut self, name: String, privileges: u8, add: bool) -> Result<()> {
        let current =
            self.grants().get(&name).copied().ok_or_else(|| {
                SqlError::new("3F000", format!("schema \"{name}\" does not exist"))
            })?;
        self.public_privileges.insert(
            name,
            if add {
                current | privileges
            } else {
                current & !privileges
            },
        );
        Ok(())
    }

    pub(super) fn table(&self) -> Table {
        let mut rows = vec![
            vec![Value::Integer(11), Value::Text("pg_catalog".into())],
            vec![Value::Integer(2200), Value::Text("public".into())],
        ];
        // Keep the identity of a namespace created before domains were available.
        if !self.entries.contains_key("information_schema") {
            rows.push(vec![
                Value::Integer(12423),
                Value::Text("information_schema".into()),
            ]);
        }
        rows.extend(
            self.entries.iter().map(|(name, oid)| {
                vec![Value::Integer(i64::from(*oid)), Value::Text(name.clone())]
            }),
        );
        for row in &mut rows {
            let Value::Integer(id) = row[0] else {
                unreachable!()
            };
            let owner = if id == 2200 {
                6171
            } else {
                self.scoped
                    .values()
                    .find(|e| e.namespace == id as u32)
                    .map_or_else(|| self.acls.schema_owner(id as u32), |e| e.owner)
            };
            row.push(Value::Integer(owner.into()));
        }
        Table {
            tablespace: None,
            heap: None,
            unlogged: false,
            autovacuum_disabled: false,
            estimated_rows: None,
            null_counts: None,
            primary_key: None,
            parents: Vec::new(),
            foreign_keys: Vec::new(),
            triggers: Vec::new(),
            rules: Vec::new(),
            unique_indexes: Vec::new(),
            ordered_indexes: Vec::new(),
            gist_indexes: Vec::new(),
            brin_indexes: Vec::new(),
            gin_indexes: Vec::new(),
            columns: vec![
                Column {
                    qualifier: Some("pg_namespace".into()),
                    name: "oid".into(),
                    ty: Type::Oid,
                },
                Column {
                    qualifier: Some("pg_namespace".into()),
                    name: "nspname".into(),
                    ty: Type::Name,
                },
                Column {
                    qualifier: Some("pg_namespace".into()),
                    name: "nspowner".into(),
                    ty: Type::Oid,
                },
            ],
            rows: rows.into(),
            checks: Default::default(),
            not_null: Default::default(),
            constraint_oids: Default::default(),
            not_null_format: Some(1),
            not_null_names: Some(Default::default()),
            defaults: Default::default(),
        }
    }
    pub(super) fn bytes(&self) -> usize {
        self.entries
            .keys()
            .map(|name| name.len() + 384)
            .sum::<usize>()
            + self
                .public_privileges
                .keys()
                .map(|s| s.len() + 64)
                .sum::<usize>()
            + self
                .scoped
                .values()
                .map(|entry| 1024 + entry.table.columns.len() * 512)
                .sum::<usize>()
            + self.acls.bytes()
            + 1536
    }

    pub(super) fn validate(&self) -> Result<()> {
        let mut ids = BTreeSet::new();
        let mut relations = BTreeSet::new();
        for (schema, entry) in &self.scoped {
            if self.entries.get(schema) != Some(&entry.namespace)
                || !relations.insert(entry.oid)
                || entry.oid < 16384
                || entry.name.is_empty()
                || entry.name.len() > 63
                || entry.table.columns.is_empty()
                || entry.table.columns.len() > 64
                || !entry.table.rows.is_empty()
                || entry.table.columns.iter().any(|c| {
                    c.name.is_empty()
                        || c.name.len() > 63
                        || !matches!(
                            c.ty,
                            Type::Bool | Type::Int2 | Type::Int4 | Type::Int8 | Type::Text
                        )
                })
            {
                return Err(limit("invalid schema table"));
            }
        }
        if self.version != 1
            || !(FIRST_USER_OID..=u32::MAX as u64 + 1).contains(&self.next_oid)
            || self
                .public_privileges
                .iter()
                .any(|(name, bits)| *bits > 3 || self.oid(name).is_none())
            || self.entries.len() > MAX_SCHEMAS
            || self.entries.iter().any(|(name, oid)| {
                name.is_empty()
                    || name.len() > 63
                    || name.contains('\0')
                    || name.starts_with("pg_")
                    || name == "public"
                    || u64::from(*oid) < FIRST_USER_OID
                    || u64::from(*oid) >= self.next_oid
                    || !ids.insert(*oid)
            })
        {
            return Err(limit("invalid stored namespace catalog"));
        }
        Ok(())
    }

    pub(super) fn create(&mut self, name: String) -> Result<u32> {
        if name.starts_with("pg_") {
            return Err(
                SqlError::new("42939", format!("unacceptable schema name \"{name}\""))
                    .detail("The prefix \"pg_\" is reserved for system schemas."),
            );
        }
        if self.oid(&name).is_some() {
            return Err(SqlError::new(
                "42P06",
                format!("schema \"{name}\" already exists"),
            ));
        }
        if name.is_empty() || name.len() > 63 || name.contains('\0') {
            return Err(SqlError::new("42602", "invalid schema name"));
        }
        if self.entries.len() == MAX_SCHEMAS || self.next_oid > u32::MAX as u64 {
            return Err(limit("namespace catalog limit exceeded"));
        }
        let oid = self.next_oid as u32;
        self.entries.insert(name, oid);
        self.next_oid += 1;
        Ok(oid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespace_charge_covers_generated_catalog_payload() {
        let mut namespaces = Namespaces::default();
        for n in 0..MAX_SCHEMAS {
            namespaces.create(format!("s{n:060}")).unwrap();
        }
        let table = namespaces.table();
        assert!(namespaces.bytes() >= table.metadata_bytes() + table.rows.bytes());
        assert!(
            Namespaces::default().bytes()
                >= Namespaces::default().table().metadata_bytes()
                    + Namespaces::default().table().rows.bytes()
        );
    }

    #[test]
    fn namespace_metadata_roundtrips_and_legacy_catalogs_load() {
        let mut catalog = Catalog::default();
        let oid = catalog.namespaces.create("Mixed.Dot".into()).unwrap();
        let encoded = serde_json::to_vec(&catalog).unwrap();
        let restored: Catalog = serde_json::from_slice(&encoded).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.namespaces.entries["Mixed.Dot"], oid);
        let mut old = serde_json::to_value(Catalog::default()).unwrap();
        old.as_object_mut().unwrap().remove("namespaces");
        let legacy: Catalog = serde_json::from_value(old).unwrap();
        legacy.validate().unwrap();
        assert!(legacy.namespaces.entries.is_empty());
    }

    #[test]
    fn malformed_namespace_metadata_is_rejected() {
        for state in [
            r#"{"version":2,"next_oid":16384,"entries":{}}"#,
            r#"{"version":1,"next_oid":16384,"entries":{"a":16384}}"#,
            r#"{"version":1,"next_oid":16385,"entries":{"a":16384,"b":16384}}"#,
            r#"{"version":1,"next_oid":16385,"entries":{"pg_bad":16384}}"#,
            r#"{"version":1,"next_oid":16385,"entries":{"public":16384}}"#,
            r#"{"version":1,"next_oid":4294967297,"entries":{}}"#,
        ] {
            let namespaces: Namespaces = serde_json::from_str(state).unwrap();
            assert!(namespaces.validate().is_err(), "{state}");
        }
    }

    #[test]
    fn namespace_limits_and_duplicate_failures_are_atomic() {
        let mut namespaces = Namespaces::default();
        for n in 0..MAX_SCHEMAS {
            namespaces.create(format!("s{n}")).unwrap();
        }
        let before = serde_json::to_vec(&namespaces).unwrap();
        for name in ["overflow", "s0", "pg_bad", "public"] {
            assert!(namespaces.create(name.into()).is_err());
            assert_eq!(serde_json::to_vec(&namespaces).unwrap(), before);
        }
        let mut exhausted = Namespaces {
            next_oid: u32::MAX as u64,
            ..Default::default()
        };
        assert_eq!(exhausted.create("last".into()).unwrap(), u32::MAX);
        assert!(exhausted.create("overflow".into()).is_err());
        exhausted.validate().unwrap();
    }
}

#[cfg(test)]
mod sql_tests {
    use super::*;
    use crate::sql::{Database, Session};
    use std::sync::Arc;
    use tokio::sync::Mutex;

    #[tokio::test]
    async fn schema_creation_is_visible_transactional_and_rejects_unsupported_forms() {
        let mut session = Session::new(Arc::new(Mutex::new(Database::memory())));
        session.query("SET search_path = ''").await.unwrap();
        session.query("BEGIN").await.unwrap();
        session.query("CREATE SCHEMA archive").await.unwrap();
        let sql = "SELECT nspname FROM pg_namespace WHERE nspname = 'archive'";
        assert_eq!(
            session.query(sql).await.unwrap().0.rows,
            [vec![Value::Text("archive".into())]]
        );
        session.query("ROLLBACK").await.unwrap();
        assert!(session.query(sql).await.unwrap().0.rows.is_empty());
        session.query("BEGIN").await.unwrap();
        session.query("CREATE SCHEMA archive").await.unwrap();
        session.query("COMMIT").await.unwrap();
        assert_eq!(session.query(sql).await.unwrap().0.rows.len(), 1);
        assert_eq!(
            session
                .query("CREATE SCHEMA archive")
                .await
                .err()
                .unwrap()
                .code,
            "42P06"
        );
        assert_eq!(
            session
                .query("CREATE SCHEMA pg_reserved")
                .await
                .err()
                .unwrap()
                .code,
            "42939"
        );
        assert!(
            session
                .query("CREATE SCHEMA IF NOT EXISTS archive")
                .await
                .is_ok()
        );
        assert!(
            session
                .query("CREATE SCHEMA IF NOT EXISTS with_object CREATE TABLE t (id integer)")
                .await
                .is_err()
        );
        assert!(
            session
                .query("SELECT nspname FROM pg_namespace WHERE nspname = 'with_object'")
                .await
                .unwrap()
                .0
                .rows
                .is_empty()
        );
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ScopedTable {
    pub(super) oid: u32,
    pub(super) namespace: u32,
    pub(super) owner: u32,
    pub(super) name: String,
    pub(super) table: Table,
}

impl Catalog {
    pub(super) fn schema_command(
        &mut self,
        cmd: crate::sql::parser::SchemaCommand,
        current: &str,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<&'static str> {
        use crate::sql::parser::SchemaCommand;
        self.namespace_catalog.take();
        match cmd {
            SchemaCommand::Rename(old, new) => {
                let oid = self.namespaces.entries.get(&old).copied().ok_or_else(|| {
                    SqlError::new("3F000", format!("schema \"{old}\" does not exist"))
                })?;
                if self.namespaces.scoped.contains_key(&old)
                    || self.routines.definitions.values().any(|f| f.schema == old)
                {
                    return Err(SqlError::new("0A000", "unsupported schema dependencies"));
                }
                if self.namespaces.oid(&new).is_some() {
                    return Err(SqlError::new(
                        "42P06",
                        format!("schema \"{new}\" already exists"),
                    ));
                }
                if new.starts_with("pg_") {
                    return Err(SqlError::new(
                        "42939",
                        format!("unacceptable schema name \"{new}\""),
                    ));
                }
                self.namespaces.entries.remove(&old);
                self.namespaces.entries.insert(new.clone(), oid);
                if let Some(p) = self.namespaces.public_privileges.remove(&old) {
                    self.namespaces.public_privileges.insert(new, p);
                }
                Ok("ALTER SCHEMA")
            }
            SchemaCommand::Elements {
                name,
                path,
                if_not_exists,
                mut statements,
            } => {
                match self.namespaces.create(name.clone()) {
                    Err(e) if if_not_exists && e.code == "42P06" => {
                        notices.push(SqlError::new(
                            "42P06",
                            format!("schema \"{name}\" already exists, skipping"),
                        ));
                        return Ok("CREATE SCHEMA");
                    }
                    other => {
                        other?;
                    }
                }
                if !statements.is_empty() && (name.contains(',') || name.trim() != name) {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported schema element search path",
                    ));
                }
                statements.sort_by_key(|s| match s {
                    Statement::Create(..) => 0,
                    Statement::CreateView(..) => 1,
                    _ => 2,
                });
                let path = format!("{name}, {path}");
                for mut stmt in statements {
                    let (Statement::Create(target, ..)
                    | Statement::CreateView(target, ..)
                    | Statement::CreateIndex(_, target, ..)) = &mut stmt
                    else {
                        return Err(SqlError::new("0A000", "unsupported schema element"));
                    };
                    if let Some(schema) = target.schema.as_ref().filter(|s| **s != name) {
                        return Err(SqlError::new(
                            "42P15",
                            format!(
                                "CREATE specifies a schema ({schema}) different from the one being created ({name})"
                            ),
                        ));
                    }
                    target.schema = Some(name.clone());
                    self.scope_statement(&mut stmt, &path)?;
                    execute_with_notices(stmt, self, EvaluationContext::default(), notices)?;
                }
                Ok("CREATE SCHEMA")
            }
            SchemaCommand::Create {
                name,
                owner,
                relation,
                columns,
            } => {
                let owner = owner.as_deref().unwrap_or(current);
                let name = name.unwrap_or_else(|| owner.into());
                let role = self.resolve_role(self.namespaces.acls.owner(), owner)?;
                if let Some(schema) = relation.schema.filter(|s| *s != name) {
                    return Err(SqlError::new(
                        "42P15",
                        format!(
                            "CREATE specifies a schema ({schema}) different from the one being created ({name})"
                        ),
                    ));
                }
                if columns.is_empty() {
                    return Err(SqlError::new("0A000", "expected a table schema element"));
                }
                let namespace = self.namespaces.create(name.clone())?;
                let oid = self.reserve_relation_oid()?;
                let fields = columns
                    .iter()
                    .map(|(n, t)| (n.as_str(), *t))
                    .collect::<Vec<_>>();
                let table = column_catalogs::relation(&relation.name, &fields, vec![]);
                self.namespaces.scoped.insert(
                    name,
                    ScopedTable {
                        oid,
                        namespace,
                        owner: role,
                        name: relation.name,
                        table,
                    },
                );
                Ok("CREATE SCHEMA")
            }
            SchemaCommand::Drop(name, cascade) => {
                if !self.namespaces.scoped.contains_key(&name) {
                    let oid = self.namespaces.entries.get(&name).copied().ok_or_else(|| {
                        SqlError::new("3F000", format!("schema \"{name}\" does not exist"))
                    })?;
                    if oid < 16384 || self.routines.definitions.values().any(|f| f.schema == name) {
                        return Err(SqlError::new(
                            "2BP01",
                            "cannot drop nonempty or system schema",
                        ));
                    }
                    self.clear_scope(&name, oid, cascade, notices)?;
                    self.namespaces.entries.remove(&name);
                    self.namespaces.acls.remove_schema(oid);
                    self.namespaces.public_privileges.remove(&name);
                    return Ok("DROP SCHEMA");
                }

                if !cascade {
                    return Err(SqlError::new(
                        "0A000",
                        "only DROP SCHEMA CASCADE is supported",
                    ));
                }
                let entry = self.namespaces.scoped.remove(&name).ok_or_else(|| {
                    SqlError::new("0A000", "only schemas with an owned table are supported")
                })?;
                if self.routines.definitions.values().any(|f| f.schema == name) {
                    return Err(SqlError::new("2BP01", "schema contains functions"));
                }
                self.namespaces.entries.remove(&name);
                self.namespaces.public_privileges.remove(&name);
                let prefix = if current == name {
                    String::new()
                } else {
                    format!("{}.", crate::sql::regclass::quote(&name))
                };
                notices.push(SqlError::new(
                    "00000",
                    format!(
                        "drop cascades to table {prefix}{}",
                        crate::sql::regclass::quote(&entry.name)
                    ),
                ));
                Ok("DROP SCHEMA")
            }
        }
    }
}
