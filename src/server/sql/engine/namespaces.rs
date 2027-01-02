use super::*;
use std::collections::BTreeSet;

mod conversions;

const FIRST_USER_OID: u64 = 16384;
const MAX_SCHEMAS: usize = 128;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Namespaces {
    version: u8,
    next_oid: u64,
    entries: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) conversions: BTreeMap<u32, conversions::Definition>,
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
            conversions: BTreeMap::new(),
            scoped: BTreeMap::new(),
            public_privileges: BTreeMap::new(),
            acls: Default::default(),
        }
    }
}

impl Namespaces {
    pub(super) fn by_oid(&self, oid: u32) -> Option<&str> {
        self.entries
            .iter()
            .find_map(|(name, &id)| (id == oid).then_some(name.as_str()))
    }
    pub(super) fn oid(&self, name: &str) -> Option<u32> {
        match name {
            "public" => Some(2200),
            "pg_catalog" => Some(11),
            "pg_toast" => Some(99),
            "information_schema" => Some(self.entries.get(name).copied().unwrap_or(12423)),
            name => self.entries.get(name).copied(),
        }
    }
    pub(super) fn public_grant(&self, schema: &str) -> u8 {
        self.public_privileges
            .get(schema)
            .copied()
            .unwrap_or_else(|| {
                u8::from(matches!(
                    schema,
                    "public" | "information_schema" | "pg_catalog"
                ))
            })
    }

    pub(super) fn grants(&self) -> BTreeMap<String, u8> {
        let mut grants = BTreeMap::from([
            ("public".into(), 1),
            ("pg_catalog".into(), 1),
            ("pg_toast".into(), 0),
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
            vec![Value::Integer(99), Value::Text("pg_toast".into())],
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
                    .iter()
                    .find_map(|(name, e)| {
                        (!name.contains('\0') && e.namespace == id as u32).then_some(e)
                    })
                    .map_or_else(|| self.acls.schema_owner(id as u32), |e| e.owner)
            };
            row.push(Value::Integer(owner.into()));
        }
        Table {
            tablespace: None,
            heap: None,
            unlogged: false,
            autovacuum_disabled: false,
            options: None,
            estimated_rows: None,
            null_counts: None,
            attribute_stats: Vec::new(),
            primary_key: None,
            parents: Vec::new(),
            inherited_slots: Vec::new(),
            dropped_slots: Vec::new(),
            declared_local: Vec::new(),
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
            replica: None,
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
                .map(|entry| 1024 + entry.table.columns.len() * 512 + entry.table.rows.bytes())
                .sum::<usize>()
            + self.conversions.len() * 512
            + self.acls.bytes()
            + 1536
    }

    pub(super) fn validate(&self) -> Result<()> {
        let mut ids = BTreeSet::new();
        let mut relations = BTreeSet::new();
        for (schema, entry) in &self.scoped {
            let (schema, child) = schema
                .split_once('\0')
                .map_or((schema.as_str(), None), |(a, b)| (a, Some(b)));
            if child.is_some_and(|s| s != entry.name)
                || self.entries.get(schema) != Some(&entry.namespace)
                || !relations.insert(entry.oid)
                || entry.oid < 16384
                || entry.name.is_empty()
                || entry.name.len() > 63
                || entry.table.columns.is_empty()
                || entry.table.columns.len() > 64
                || !entry.table.rows.is_empty()
                    && (child.is_none()
                        || entry.table.columns.len() != 1
                        || entry.table.rows.len() > MAX_ROWS
                        || entry
                            .table
                            .rows
                            .iter()
                            .any(|row| !matches!(row.as_slice(), [Value::Integer(_)])))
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
        self.validate_conversions(&mut ids)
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) revoke_insert: bool,
    pub(super) oid: u32,
    pub(super) namespace: u32,
    pub(super) owner: u32,
    pub(super) name: String,
    pub(super) table: Table,
}

impl Catalog {
    pub(in crate::sql) fn reindex_targets(&self, name: &str) -> Result<Vec<RelationName>> {
        let oid = self
            .namespaces
            .oid(name)
            .ok_or_else(|| limit("schema missing after reindex check"))?;
        if matches!(oid, 11 | 99) || name == "information_schema" {
            return Err(SqlError::new(
                "0A000",
                "reindex of a system schema is unsupported",
            ));
        }
        Ok(self
            .tables
            .iter()
            .filter(|(key, table)| {
                scoped::unpack(key).map_or(2200, |(id, _)| id) == oid
                    && (table.index_names().next().is_some()
                        || table
                            .options
                            .as_ref()
                            .is_some_and(|o| o.toast_index.is_some()))
            })
            .map(|(key, _)| RelationName::new(Some("public".to_owned()), key.clone()))
            .collect())
    }

    pub(in crate::sql) fn check_reindex_schema(&self, name: &str, actor: u32) -> Result<()> {
        let id = self
            .namespaces
            .oid(name)
            .ok_or_else(|| SqlError::new("3F000", format!("schema \"{name}\" does not exist")))?;
        let acl = &self.namespaces.acls;
        if actor != 10 && !acl.inherits(actor, acl.schema_owner(id)) {
            return Err(SqlError::new(
                "42501",
                format!("must be owner of schema {name}"),
            ));
        }
        Ok(())
    }

    pub(super) fn schema_command(
        &mut self,
        cmd: crate::sql::parser::SchemaCommand,
        current: &str,
        path: &str,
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
                if let Some(registry) = self.enums.as_mut() {
                    for def in registry.definitions.values_mut() {
                        if def.composite_schema.as_ref() == Some(&old) {
                            def.composite_schema = Some(new.clone());
                        }
                        if def.companion_schema.as_ref() == Some(&old) {
                            def.companion_schema = Some(new.clone());
                        }
                    }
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
                        revoke_insert: false,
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
                self.namespaces
                    .drop_schema_conversions(&name, cascade, notices)?;
                if let Some(def) = self
                    .enum_types()
                    .definitions
                    .values()
                    // An explicitly named multirange companion may belong to
                    // a range outside this schema. Keep that dependency guarded.
                    .find(|def| {
                        def.array_schema() == Some(&name)
                            && (!cascade
                                || def.composite_schema.is_none()
                                || self.namespaces.scoped.contains_key(&name))
                    })
                {
                    if cascade {
                        return Err(SqlError::new(
                            "0A000",
                            "schema cascade through user types is unsupported",
                        ));
                    }
                    let mut details = vec![format!(
                        "type {} depends on schema {name}",
                        crate::sql::regclass::quote(&def.name)
                    )];
                    for (table, relation) in &self.tables {
                        for column in &relation.columns {
                            if Some(column.ty.oid() as u32) == def.multirange_oid {
                                details.push(format!(
                                    "column {} of table {} depends on type {}",
                                    crate::sql::regclass::quote(&column.name),
                                    crate::sql::regclass::quote(crate::sql::relation::unqualified(
                                        table
                                    )),
                                    def.companion_sql()
                                ));
                            }
                        }
                    }
                    return Err(SqlError::new(
                        "2BP01",
                        format!("cannot drop schema {name} because other objects depend on it"),
                    )
                    .detail(details.join("\n"))
                    .hint("Use DROP ... CASCADE to drop the dependent objects too."));
                }
                let mut children = self
                    .namespaces
                    .scoped
                    .iter()
                    .filter(|(key, _)| {
                        key.split_once('\0')
                            .is_some_and(|(schema, _)| schema == name)
                    })
                    .map(|(key, t)| (t.oid, key.clone(), t.name.clone()))
                    .collect::<Vec<_>>();
                if !children.is_empty() {
                    if !cascade {
                        return Err(SqlError::new("2BP01", "schema is not empty"));
                    }
                    children.sort_by_key(|c| c.0);
                    let mut details = vec![];
                    for (_, key, table) in children {
                        self.namespaces.scoped.remove(&key);
                        details.push(format!(
                            "drop cascades to table {}.{}",
                            crate::sql::regclass::quote(&name),
                            crate::sql::regclass::quote(&table)
                        ));
                    }
                    if details.len() == 1 {
                        notices.push(SqlError::new("00000", details.remove(0)));
                    } else {
                        notices.push(
                            SqlError::new(
                                "00000",
                                format!("drop cascades to {} other objects", details.len()),
                            )
                            .detail(details.join("\n")),
                        );
                    }
                    self.class_catalog.take();
                    self.column_catalogs = Default::default();
                }
                if !self.namespaces.scoped.contains_key(&name) {
                    let oid = self.namespaces.entries.get(&name).copied().ok_or_else(|| {
                        SqlError::new("3F000", format!("schema \"{name}\" does not exist"))
                    })?;
                    if oid < 16384 {
                        return Err(SqlError::new(
                            "2BP01",
                            "cannot drop nonempty or system schema",
                        ));
                    }
                    self.clear_scope(&name, oid, cascade, path, notices)?;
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

impl Catalog {
    pub(in crate::sql) fn scoped_insert_denied(&self, name: &RelationName, actor: u32) -> bool {
        name.schema
            .as_ref()
            .and_then(|s| self.namespaces.scoped.get(&format!("{s}\0{}", name.name)))
            .is_some_and(|t| t.owner == actor && t.revoke_insert)
    }

    pub(super) fn create_scoped_as(
        &mut self,
        mut statement: Statement,
        ctx: EvaluationContext,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<Output> {
        let Statement::CreateAs(name, _, query, _, _) = &mut statement else {
            unreachable!()
        };
        let schema = name.schema.take().unwrap();
        let owner = ctx.role_oid.unwrap_or(10);
        let namespace = self
            .namespaces
            .oid(&schema)
            .ok_or_else(|| SqlError::new("3F000", format!("schema \"{schema}\" does not exist")))?;
        if namespace < 16384
            || !query.simple_series()
            || self.namespaces.scoped.len() >= MAX_RELATIONS
        {
            return Err(SqlError::new(
                "0A000",
                "scoped CTAS requires an integer series in a user schema",
            ));
        }
        if !self.effective_role(ctx.role_oid)?.1
            && !self
                .namespaces
                .acls
                .schema_create(owner, &schema, &self.namespaces)
        {
            return Err(SqlError::new(
                "42501",
                format!("permission denied for schema {schema}"),
            ));
        }
        let name = name.name.clone();
        if self
            .relation_oids
            .contains_key(&self.schema_relation(&schema, &name)?)
            || self
                .namespaces
                .scoped
                .values()
                .any(|e| e.namespace == namespace && e.name == name)
        {
            return Err(SqlError::new(
                "42P07",
                format!("relation \"{name}\" already exists"),
            ));
        }
        let mut scratch = Catalog::default();
        let out = execute_from(statement, &mut scratch, ctx, notices, None)?;
        let table = scratch
            .tables
            .remove(&name)
            .ok_or_else(|| limit("missing CTAS result"))?;
        let entry = ScopedTable {
            oid: self.reserve_relation_oid()?,
            namespace,
            owner,
            name: name.clone(),
            table,
            revoke_insert: self.default_no_insert(owner),
        };
        self.namespaces
            .scoped
            .insert(format!("{schema}\0{name}"), entry);
        self.class_catalog.take();
        self.column_catalogs = Default::default();
        self.validate()?;
        Ok(out)
    }
}
