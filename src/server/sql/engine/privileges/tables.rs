use super::*;
use crate::sql::{SearchPath, parser::TableGrant};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub(super) grantor: u32,
    pub(super) grantee: u32,
    rights: u8,
    options: u8,
}

const INSERT: u8 = 1;
const SELECT: u8 = 2;
const UPDATE: u8 = 4;
const DELETE: u8 = 8;
const TRUNCATE: u8 = 16;
const MAINTAIN: u8 = 128;

impl Privileges {
    pub(super) fn validate_table_rights(&self, catalog: &Catalog) -> Result<()> {
        let roles = self.role_oids().into_values().collect::<BTreeSet<_>>();
        if self.defaults.iter().any(|(owner, schema, recipient)| {
            !roles.contains(owner)
                || !roles.contains(recipient)
                || !catalog
                    .namespaces
                    .grants()
                    .into_keys()
                    .any(|n| catalog.namespaces.oid(&n) == Some(*schema))
        }) {
            return Err(limit("invalid default privilege metadata"));
        }
        for (&oid, entries) in &self.table_rights {
            let mut keys = BTreeSet::new();
            if !catalog.relation_oids.iter().any(|(n, id)| {
                *id == oid && (catalog.tables.contains_key(n) || catalog.views.contains_key(n))
            }) || entries.iter().any(|e| {
                e.rights == 0
                    || e.options & !e.rights != 0
                    || !roles.contains(&e.grantor)
                    || !roles.contains(&e.grantee)
                    || !keys.insert((e.grantee, e.grantor))
            }) {
                return Err(limit("invalid named table privilege metadata"));
            }
        }
        Ok(())
    }
    pub(in crate::sql::engine) fn may_insert(&self, actor: u32, oid: u32) -> bool {
        actor == 10
            || self.superusers().contains(&actor)
            || self.inherits(actor, self.owner_id(oid))
            || self.table_rights.get(&oid).is_some_and(|entries| {
                entries
                    .iter()
                    .any(|entry| entry.rights & INSERT != 0 && self.inherits(actor, entry.grantee))
            })
    }
    pub(super) fn table_lock(&self, actor: u32, oid: u32, mode: &str) -> bool {
        let permitted = MAINTAIN
            | UPDATE
            | DELETE
            | TRUNCATE
            | match mode {
                "AccessShareLock" => SELECT | INSERT,
                "RowShareLock" | "RowExclusiveLock" => INSERT,
                _ => 0,
            };
        self.table_rights.get(&oid).is_some_and(|entries| {
            entries
                .iter()
                .any(|entry| entry.rights & permitted != 0 && self.inherits(actor, entry.grantee))
        })
    }
    pub(super) fn table_acl(&self, oid: u32, entries: &[Entry]) -> Value {
        let name = |id| {
            self.roles
                .iter()
                .find(|(_, r)| r.oid == id)
                .map_or_else(|| role(self.owner()), |(n, _)| role(n))
        };
        let owner = name(self.owner_id(oid));
        let select = self.objects.get(&oid);
        let rights = if select.is_some_and(|g| g.select == Some(false)) {
            "awdDxtm"
        } else {
            "arwdDxtm"
        };
        let mut items = vec![format!("{owner}={rights}/{owner}")];
        if select.is_some_and(|g| g.public_select) {
            items.push(format!("=r/{owner}"));
        }
        for entry in entries {
            let mut flags = String::new();
            for (i, c) in "arwdDxtm".chars().enumerate() {
                if entry.rights & (1 << i) != 0 {
                    flags.push(c);
                }
                if entry.options & (1 << i) != 0 {
                    flags.push('*');
                }
            }
            items.push(format!(
                "{}={flags}/{}",
                name(entry.grantee),
                name(entry.grantor)
            ));
        }
        acl(items)
    }
}

impl Catalog {
    pub(super) fn table_grant(
        &mut self,
        g: TableGrant,
        actor: u32,
        path: SearchPath,
    ) -> Result<&'static str> {
        require_writable_with_path(&g.name, path, "relation")?;
        if !self.tables.contains_key(&g.name.name) && !self.views.contains_key(&g.name.name) {
            return Err(SqlError::new(
                "42P01",
                format!("relation \"{}\" does not exist", g.name),
            ));
        }
        let oid = self.relation_oids[&g.name.name];
        let owner = self.relation_owner(oid);
        let roles = g
            .roles
            .iter()
            .map(|n| self.resolve_role(self.namespaces.acls.owner(), n))
            .collect::<Result<Vec<_>>>()?;
        let acl = &mut self.namespaces.acls;
        let grantor = if acl.inherits(actor, owner) {
            owner
        } else {
            actor
        };
        let entries = acl.table_rights.entry(oid).or_insert_with(|| {
            acl.updates
                .remove(&oid)
                .unwrap_or_default()
                .into_iter()
                .map(|grantee| Entry {
                    grantor: 10,
                    grantee,
                    rights: UPDATE,
                    options: 0,
                })
                .collect()
        });
        if grantor != owner
            && !entries
                .iter()
                .any(|e| e.grantee == grantor && e.options & g.rights == g.rights)
        {
            return Err(SqlError::new(
                "42501",
                format!("permission denied for table {}", g.name),
            ));
        }
        for grantee in roles {
            if grantee == owner || grantee == grantor {
                return Err(SqlError::new(
                    "0A000",
                    "granting to owner or grantor is unsupported",
                ));
            }
            let key = |e: &Entry| e.grantor == grantor && e.grantee == grantee;
            if g.grant {
                let options = if g.option { g.rights } else { 0 };
                if let Some(entry) = entries.iter_mut().find(|e| key(e)) {
                    entry.rights |= g.rights;
                    entry.options |= options;
                } else {
                    entries.push(Entry {
                        grantor,
                        grantee,
                        rights: g.rights,
                        options,
                    });
                }
            } else {
                if entries
                    .iter()
                    .any(|e| e.grantor == grantee && e.rights & g.rights != 0)
                {
                    return Err(SqlError::new("2BP01", "dependent privileges exist"));
                }
                if let Some(entry) = entries.iter_mut().find(|e| key(e)) {
                    entry.rights &= !g.rights;
                    entry.options &= !g.rights;
                }
                entries.retain(|e| e.rights != 0);
            }
        }
        self.class_catalog.take();
        Ok(if g.grant { "GRANT" } else { "REVOKE" })
    }
}

fn prune(entries: &mut Vec<Entry>, owner: u32) {
    // Keep only rights supported by an unbroken grant-option path from the owner.
    let mut options = BTreeMap::from([(owner, u8::MAX)]);
    loop {
        let mut changed = false;
        for e in entries.iter() {
            let available = options.get(&e.grantor).copied().unwrap_or(0) & e.options;
            let prior = options.entry(e.grantee).or_default();
            if available & !*prior != 0 {
                *prior |= available;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    entries.retain_mut(|e| {
        e.rights &= options.get(&e.grantor).copied().unwrap_or(0);
        e.options &= e.rights;
        e.rights != 0
    });
}
impl Catalog {
    pub(super) fn drop_owned(&mut self, actor: u32, names: Vec<String>) -> Result<()> {
        let mut ids = BTreeSet::new();
        for name in names {
            let id = self.resolve_role(self.namespaces.acls.owner(), &name)?;
            if !self.namespaces.acls.inherits(actor, id) {
                return Err(SqlError::new("42501","permission denied to drop objects").detail(format!("Only roles with privileges of role \"{name}\" may drop objects owned by it.")));
            }
            if id == 10 {
                return Err(SqlError::new("0A000", "cannot drop bootstrap objects"));
            }
            ids.insert(id);
        }
        let owned = |name: &String| ids.contains(&self.relation_owner(self.relation_oids[name]));
        let views = self
            .views
            .keys()
            .filter(|n| owned(n))
            .cloned()
            .collect::<Vec<_>>();
        let tables = self
            .tables
            .keys()
            .filter(|n| owned(n))
            .map(|n| RelationName {
                position: None,
                schema: Some("public".into()),
                name: n.clone(),
            })
            .collect::<Vec<_>>();
        let schemas = self
            .namespaces
            .grants()
            .into_keys()
            .filter(|n| {
                self.namespaces
                    .oid(n)
                    .is_some_and(|oid| ids.contains(&self.namespaces.acls.schema_owner(oid)))
            })
            .collect::<Vec<_>>();
        let mut pending = views;
        while !pending.is_empty() {
            let i = pending
                .iter()
                .position(|n| self.require_no_view_dependents(n).is_ok())
                .ok_or_else(|| SqlError::new("2BP01", "cannot drop dependent views"))?;
            self.drop_view(
                RelationName {
                    position: None,
                    schema: Some("public".into()),
                    name: pending.swap_remove(i),
                },
                SearchPath::Public,
                false,
                &mut Vec::new(),
            )?;
        }
        if !tables.is_empty() {
            drop_tables::execute(self, &tables, SearchPath::Public)?;
        }
        let sequences = self
            .sequences
            .keys()
            .filter(|n| ids.contains(&self.relation_owner(self.relation_oids[*n])))
            .cloned()
            .collect::<Vec<_>>();
        for name in sequences {
            execute_with_context(
                Statement::DropSequence(RelationName {
                    position: None,
                    schema: Some("public".into()),
                    name,
                }),
                self,
                EvaluationContext::default(),
            )?;
        }
        let functions = self
            .routines
            .definitions
            .iter()
            .filter(|(oid, _)| ids.contains(&self.relation_owner(**oid)))
            .map(|(_, f)| {
                (
                    RelationName::new(Some(f.schema.clone()), f.name.clone()),
                    f.types(),
                )
            })
            .collect::<Vec<_>>();
        for (name, types) in functions {
            self.drop_routine(
                name,
                Some(&types),
                SearchPath::Public,
                crate::sql::parser::RoutineKind::Routine,
            )?;
        }
        let types = self
            .enum_types()
            .definitions
            .iter()
            .rev()
            .filter(|(oid, _)| ids.contains(&self.relation_owner(**oid)))
            .map(|(_, t)| {
                (
                    RelationName::new(t.composite_schema.clone(), t.name.clone()),
                    t.relation.is_some(),
                )
            })
            .collect::<Vec<_>>();
        for (name, composite) in types {
            if composite {
                self.cast_ddl(
                    crate::sql::base::Ddl::DropType(name, false),
                    EvaluationContext::default(),
                    &mut Vec::new(),
                )?;
            } else {
                self.change_enum(
                    name,
                    crate::sql::parser::EnumChange::Drop,
                    SearchPath::Public,
                )?;
            }
        }
        let acl = &mut self.namespaces.acls;
        acl.defaults
            .retain(|(owner, _, recipient)| !ids.contains(owner) && !ids.contains(recipient));
        for role in acl.roles.values_mut() {
            if ids.contains(&role.oid) {
                role.database = None;
            }
        }
        for grants in acl.rights.values_mut() {
            grants.retain(|role| !ids.contains(role));
        }
        for grants in acl.updates.values_mut() {
            grants.retain(|role| !ids.contains(role));
        }
        acl.updates.retain(|_, roles| !roles.is_empty());
        for grants in acl.schema_rights.values_mut() {
            grants.retain(|role, _| !ids.contains(role));
        }
        acl.schema_rights.retain(|_, roles| !roles.is_empty());
        for (oid, entries) in &mut acl.table_rights {
            entries.retain(|e| !ids.contains(&e.grantor) && !ids.contains(&e.grantee));
            let owner = acl.owners.get(oid).copied().unwrap_or(10);
            prune(entries, owner);
        }
        let user = self.namespaces.acls.owner().to_owned();
        for schema in schemas {
            self.schema_command(
                crate::sql::parser::SchemaCommand::Drop(schema, false),
                &user,
                &mut Vec::new(),
            )?;
        }
        Ok(())
    }
}

impl Catalog {
    pub(super) fn default_grant(
        &mut self,
        actor: u32,
        owner: &str,
        schema: &str,
        recipient: &str,
        grant: bool,
    ) -> Result<()> {
        let creator = self.resolve_role(self.namespaces.acls.owner(), owner)?;
        let role = self.resolve_role(self.namespaces.acls.owner(), recipient)?;
        if !self.namespaces.acls.inherits(actor, creator) {
            return Err(SqlError::new(
                "42501",
                "permission denied to change default privileges",
            ));
        }
        let ns = self
            .namespaces
            .oid(schema)
            .ok_or_else(|| SqlError::new("3F000", format!("schema \"{schema}\" does not exist")))?;
        if creator == role || creator == 10 || role == 10 {
            return Err(SqlError::new(
                "0A000",
                "default grants require two distinct non-bootstrap roles",
            ));
        }
        let entry = (creator, ns, role);
        if grant {
            self.namespaces.acls.defaults.insert(entry);
        } else {
            self.namespaces.acls.defaults.remove(&entry);
        }
        Ok(())
    }
    pub(in crate::sql::engine) fn apply_default_grants(&mut self, name: &str, actor: u32) {
        if !self.tables.contains_key(name) && !self.views.contains_key(name) {
            return;
        }
        let ns = scoped::unpack(name).map_or(2200, |(id, _)| id);
        let oid = self.relation_oids[name];
        let acl = &mut self.namespaces.acls;
        for &(owner, schema, grantee) in &acl.defaults {
            if owner == actor && schema == ns {
                let entries = acl.table_rights.entry(oid).or_default();
                if !entries
                    .iter()
                    .any(|e| e.grantee == grantee && e.grantor == actor)
                {
                    entries.push(Entry {
                        grantor: actor,
                        grantee,
                        rights: u8::MAX,
                        options: 0,
                    });
                }
            }
        }
    }
}
