use super::*;
use crate::sql::{SearchPath, parser::Administration};

const MAX_ROLES: usize = 128;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Role {
    oid: u32,
    login: bool,
    create_role: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    superuser: bool,
}

impl Privileges {
    pub(in crate::sql::engine) fn role_oids(&self) -> std::collections::BTreeMap<String, u32> {
        self.roles
            .iter()
            .map(|(n, r)| (n.clone(), r.oid))
            .chain([(self.owner().to_owned(), 10)])
            .collect()
    }
    pub(in crate::sql::engine) fn owner_id(&self, oid: u32) -> u32 {
        self.owners.get(&oid).copied().unwrap_or(10)
    }
    pub(super) fn auth_rows(&self) -> Vec<Vec<Value>> {
        let row = |name: &str, oid: u32, superuser, create, login| {
            vec![
                Value::Integer(oid.into()),
                Value::Text(name.to_owned()),
                Value::Bool(superuser),
                Value::Bool(create),
                Value::Bool(login),
            ]
        };
        std::iter::once(row(self.owner(), 10, true, true, true))
            .chain(
                self.roles
                    .iter()
                    .map(|(n, r)| row(n, r.oid, r.superuser, r.create_role, r.login)),
            )
            .collect()
    }
    pub(super) fn validate_roles(&self, catalog: &Catalog) -> Result<()> {
        let mut ids = BTreeSet::new();
        if self.roles.len() > MAX_ROLES
            || self.roles.iter().any(|(name, r)| {
                name.is_empty()
                    || name == self.owner()
                    || name.len() > 63
                    || name.contains('\0')
                    || !(relation_identity::FIRST_USER_OID..catalog.next_relation_oid.unwrap_or(0))
                        .contains(&u64::from(r.oid))
                    || !ids.insert(r.oid)
            })
            || self.owners.iter().any(|(rel, id)| {
                !ids.contains(id)
                    || !catalog
                        .tables
                        .keys()
                        .any(|n| catalog.relation_oids.get(n) == Some(rel))
            })
        {
            return Err(limit("invalid stored role or ownership metadata"));
        }
        Ok(())
    }
}

impl Catalog {
    pub(in crate::sql) fn resolve_role(&self, session: &str, name: &str) -> Result<u32> {
        let acl = &self.namespaces.acls;
        if session != acl.owner() {
            return Err(SqlError::new(
                "42501",
                format!("permission denied to set role \"{name}\""),
            ));
        }
        if name == session {
            return Ok(10);
        }
        acl.roles
            .get(name)
            .map(|r| r.oid)
            .ok_or_else(|| SqlError::new("22023", format!("role \"{name}\" does not exist")))
    }
    pub(in crate::sql) fn effective_role(&self, role: Option<u32>) -> Result<(&str, bool)> {
        let acl = &self.namespaces.acls;
        let oid = role.unwrap_or(10);
        if oid == 10 {
            return Ok((acl.owner(), true));
        }
        acl.roles
            .iter()
            .find(|(_, r)| r.oid == oid)
            .map(|(name, r)| (name.as_str(), r.superuser))
            .ok_or_else(|| SqlError::new("42704", format!("role with OID {oid} does not exist")))
    }

    pub(in crate::sql::engine) fn administer(
        &mut self,
        cmd: Administration,
        user: &str,
        role: Option<u32>,
        path: SearchPath,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<Output> {
        use Administration::*;
        if let SecurityLabel(provider) = cmd {
            return Err(SqlError::new(
                "22023",
                match provider {
                    Some(name) => format!("security label provider \"{name}\" is not loaded"),
                    None => "no security label providers have been loaded".to_owned(),
                },
            ));
        }
        if user != self.namespaces.acls.owner() || !self.effective_role(role)?.1 {
            return Err(SqlError::new(
                "0A000",
                "administration requires the bootstrap user",
            ));
        }
        let mut candidate = self.clone();
        candidate.bootstrap_user(user);
        let tag = match cmd {
            Schema(command) => {
                candidate.schema_command(*command, self.effective_role(role)?.0, notices)?
            }
            Comparison(name, definition) => {
                if !path.public_visible(None) {
                    return Err(SqlError::new("0A000", "public schema required"));
                }
                if let Some((function, commutator, negator)) = definition {
                    candidate.create_comparison(name, function, commutator, negator)?;
                    "CREATE OPERATOR"
                } else {
                    candidate.drop_comparison(&name)?;
                    "DROP OPERATOR"
                }
            }
            DomainEquality(ty, function) => {
                if !path.public_visible(None)
                    || candidate.enum_types().domain(ty.oid() as u32).is_none()
                {
                    return Err(SqlError::new("42704", "domain is not visible"));
                }
                let key = ty.oid() as u32;
                if let Some(name) = function {
                    let schema = candidate.function_schema(&name, path)?;
                    let oid = candidate
                        .function_oid(&schema, &name.name, &[ty, ty])
                        .ok_or_else(|| {
                            SqlError::new("42883", "operator function does not exist")
                        })?;
                    if !candidate.routines.definitions[&oid]
                        .sql
                        .as_ref()
                        .is_some_and(|s| s.result == Type::Bool)
                    {
                        return Err(SqlError::new(
                            "0A000",
                            "only boolean equality operators are supported",
                        ));
                    }
                    if candidate.routines.equalities.insert(key, oid).is_some() {
                        return Err(SqlError::new("42723", "operator = already exists"));
                    }
                    "CREATE OPERATOR"
                } else {
                    candidate
                        .routines
                        .equalities
                        .remove(&key)
                        .ok_or_else(|| SqlError::new("42883", "operator does not exist"))?;
                    "DROP OPERATOR"
                }
            }
            CreateRole {
                name,
                login,
                create_role,
                superuser,
            } => {
                let acl = &candidate.namespaces.acls;
                if name == user || acl.roles.contains_key(&name) {
                    return Err(SqlError::new(
                        "42710",
                        format!("role \"{name}\" already exists"),
                    ));
                }
                if name.starts_with("pg_") || matches!(name.as_str(), "public" | "none") {
                    return Err(SqlError::new(
                        "42939",
                        format!("role name \"{name}\" is reserved"),
                    ));
                }
                if acl.roles.len() >= MAX_ROLES {
                    return Err(limit("role count limit exceeded"));
                }
                let oid = candidate.reserve_relation_oid()?;
                candidate.namespaces.acls.roles.insert(
                    name,
                    Role {
                        oid,
                        login,
                        create_role,
                        superuser,
                    },
                );
                "CREATE ROLE"
            }
            DropRole(name, missing_ok) => {
                if name == user {
                    return Err(SqlError::new("55006", "current user cannot be dropped"));
                }
                let acl = &mut candidate.namespaces.acls;
                let Some(role) = acl.roles.remove(&name) else {
                    let message = format!("role \"{name}\" does not exist");
                    if missing_ok {
                        notices.push(crate::sql::SqlError::new(
                            "00000",
                            format!("{message}, skipping"),
                        ));
                        return Ok(Output::command("DROP ROLE"));
                    }
                    return Err(SqlError::new("42704", message));
                };
                let dependent = candidate
                    .tables
                    .keys()
                    .filter(|n| acl.owner_id(candidate.relation_oids[*n]) == role.oid)
                    .map(|n| format!("owner of table {}", regclass::quote(n)))
                    .chain(
                        candidate
                            .namespaces
                            .scoped
                            .iter()
                            .filter(|(_, t)| t.owner == role.oid)
                            .map(|(n, _)| format!("owner of schema {}", regclass::quote(n))),
                    )
                    .collect::<Vec<_>>();
                if !dependent.is_empty() {
                    return Err(SqlError::new(
                        "2BP01",
                        format!(
                            "role \"{name}\" cannot be dropped because some objects depend on it"
                        ),
                    )
                    .detail(dependent.join("\n")));
                }
                "DROP ROLE"
            }
            Owner(name, owner) => {
                require_writable_with_path(&name, path, "table")?;
                let target = table_with_path(&candidate, &name, path)?;
                let oid = candidate.relation_oids[&name.name];
                if target.index_names().next().is_some()
                    || candidate.namespaces.acls.objects.contains_key(&oid)
                    || candidate
                        .sequence_owners
                        .values()
                        .any(|s| s.table == name.name)
                {
                    return Err(SqlError::new(
                        "0A000",
                        "ownership transfer with indexes, grants or owned sequences is unsupported",
                    ));
                }
                let acl = &mut candidate.namespaces.acls;
                if owner == user {
                    acl.owners.remove(&oid);
                } else {
                    let role = acl.roles.get(&owner).ok_or_else(|| {
                        SqlError::new("42704", format!("role \"{owner}\" does not exist"))
                    })?;
                    acl.owners.insert(oid, role.oid);
                }
                "ALTER TABLE"
            }
            CreateDomain(name, base, labels) => {
                candidate.create_domain(base, name, path, labels)?;
                "CREATE DOMAIN"
            }
            DropDomain(name) => {
                candidate.drop_domain(name, path)?;
                "DROP DOMAIN"
            }
            SecurityLabel(_) => unreachable!(),
        };
        candidate.column_catalogs = Default::default();
        candidate.class_catalog.take();
        candidate.validate()?;
        *self = candidate;
        Ok(Output::command(tag))
    }
}
