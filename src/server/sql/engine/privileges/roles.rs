use super::*;
mod membership;
use crate::sql::{parser::Administration, password};

const MAX_ROLES: usize = 128;
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Role {
    pub(super) oid: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) revoke_insert: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) connections: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) search_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) database: Option<(u32, bool)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) memberships: BTreeMap<u32, membership::Membership>,
    login: bool,
    create_role: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    superuser: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    no_inherit: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    create_db: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    replication: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    bypass_rls: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) verifier: Option<String>,
}

impl Role {
    fn apply(
        &mut self,
        name: &str,
        options: crate::sql::parser::RoleOptions,
        context: EvaluationContext,
        notices: &mut Vec<SqlError>,
    ) -> Result<()> {
        if let Some(path) = options.search_path {
            self.search_path = path;
        }
        if let Some(n) = options.connections {
            self.connections = Some(n)
        }
        if options.sysid {
            notices.push(SqlError::new("00000", "SYSID can no longer be specified"))
        }
        if let Some(input) = options.password {
            self.verifier = match input {
                None => None,
                Some(input) => password::store(name, input, context.password_policy, notices)?,
            };
        }
        if let Some(v) = options.login {
            self.login = v;
        }
        if let Some(v) = options.create_role {
            self.create_role = v;
        }
        if let Some(v) = options.superuser {
            self.superuser = v;
        }
        if let Some(v) = options.inherit {
            self.no_inherit = !v;
        }
        if let Some(v) = options.create_db {
            self.create_db = v;
        }
        if let Some(v) = options.replication {
            self.replication = v;
        }
        if let Some(v) = options.bypass_rls {
            self.bypass_rls = v;
        }
        Ok(())
    }
    fn auth_row(&self, name: &str) -> Vec<Value> {
        vec![
            Value::Integer(self.oid.into()),
            Value::Text(name.to_owned()),
            Value::Bool(self.superuser),
            Value::Bool(!self.no_inherit),
            Value::Bool(self.create_role),
            Value::Bool(self.create_db),
            Value::Bool(self.login),
            Value::Bool(self.replication),
            Value::Bool(self.bypass_rls),
            Value::Integer(self.connections.unwrap_or(-1).into()),
            self.verifier.clone().map_or(Value::Null, Value::Text),
            Value::Null,
        ]
    }
}

impl Privileges {
    pub(super) fn superusers(&self) -> Vec<u32> {
        self.roles
            .values()
            .filter(|r| r.superuser)
            .map(|r| r.oid)
            .collect()
    }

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
        let bootstrap = Role {
            oid: 10,
            superuser: true,
            create_role: true,
            create_db: true,
            login: true,
            replication: true,
            bypass_rls: true,
            no_inherit: false,
            verifier: None,
            ..Role::default()
        };
        std::iter::once(bootstrap.auth_row(self.owner()))
            .chain(
                catalog_links::bootstrap("pg_authid")
                    .rows
                    .iter()
                    .cloned()
                    .map(|mut row| {
                        row.extend([Value::Null, Value::Null]);
                        row
                    }),
            )
            .chain(self.roles.iter().map(|(n, r)| r.auth_row(n)))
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
                    || r.search_path.as_ref().is_some_and(|s| {
                        s.is_empty()
                            || s.len() > 63
                            || !s
                                .bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                    })
                    || r.verifier.as_deref().is_some_and(|s| !password::valid(s))
                    || !ids.insert(r.oid)
            })
            || !self.membership_valid(&ids)
            || self.schema_owners.iter().any(|(oid, id)| {
                !ids.contains(id)
                    || !catalog
                        .namespaces
                        .grants()
                        .keys()
                        .any(|n| catalog.namespaces.oid(n) == Some(*oid))
            })
            || self.owners.iter().any(|(rel, id)| {
                !ids.contains(id)
                    || !catalog.routines.definitions.contains_key(rel)
                        && !catalog.enum_types().definitions.contains_key(rel)
                        && !catalog
                            .tables
                            .keys()
                            .chain(catalog.views.keys())
                            .chain(catalog.sequences.keys())
                            .any(|n| catalog.relation_oids.get(n) == Some(rel))
            })
        {
            return Err(limit("invalid stored role or ownership metadata"));
        }
        Ok(())
    }
}

impl Catalog {
    pub(in crate::sql::engine) fn default_no_insert(&self, id: u32) -> bool {
        self.namespaces
            .acls
            .roles
            .values()
            .any(|r| r.oid == id && r.revoke_insert)
    }
    pub(in crate::sql) fn switch_role(
        &self,
        user: &str,
        actor: Option<u32>,
        target: &str,
    ) -> Result<u32> {
        let id = self.lookup_role(user, target, "22023")?;
        if let Some(role) = actor {
            if !self.effective_role(actor)?.1 && !self.namespaces.acls.can_set(role, id) {
                return Err(SqlError::new(
                    "42501",
                    format!("permission denied to set role \"{target}\""),
                ));
            }
        }
        Ok(id)
    }
    pub(in crate::sql) fn resolve_role(&self, session: &str, name: &str) -> Result<u32> {
        self.lookup_role(session, name, "42704")
    }
    fn lookup_role(&self, session: &str, name: &str, missing: &'static str) -> Result<u32> {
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
            .ok_or_else(|| SqlError::new(missing, format!("role \"{name}\" does not exist")))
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
        context: EvaluationContext,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<Output> {
        use Administration::*;
        let role = context.role_oid;
        let path = context.search_path;
        if let SecurityLabel(provider) = cmd {
            return Err(SqlError::new(
                "22023",
                match provider {
                    Some(name) => format!("security label provider \"{name}\" is not loaded"),
                    None => "no security label providers have been loaded".to_owned(),
                },
            ));
        }
        if user != self.namespaces.acls.owner() {
            return Err(SqlError::new(
                "0A000",
                "administration requires the bootstrap user",
            ));
        }
        let actor = if self.effective_role(role)?.1 {
            10
        } else {
            role.unwrap_or(10)
        };
        if actor != 10 {
            if let Operator(op) = &cmd {
                self.check_operator_permissions(op, actor)?
            } else {
                self.namespaces.acls.permitted(actor, &cmd)?
            }
        }
        let mut candidate = self.clone();
        candidate.bootstrap_user(user);
        let tag = match cmd {
            Conversion(command) => candidate.conversion_command(*command, context)?,
            CreateBoxClass(spec) => candidate.create_box_class(*spec, context.search_path)?,
            CreateMethod(name, table, handler) => candidate.create_method(name, table, handler)?,
            DropCatalog(
                crate::sql::parser::administration::CatalogObject::AccessMethod,
                name,
                _,
            ) if candidate.methods.contains_key(&name.name) => candidate.drop_method(&name.name)?,
            Foreign(command) => candidate.foreign_command(*command, context, notices)?,
            DefaultInsert(name, grant) => {
                let roles = &mut candidate.namespaces.acls.roles;
                let role = roles.get_mut(&name).ok_or_else(|| {
                    SqlError::new("42704", format!("role \"{name}\" does not exist"))
                })?;
                role.revoke_insert = !grant;
                "ALTER DEFAULT PRIVILEGES"
            }
            RoleCommand(cmd) => {
                use crate::sql::parser::RoleCommand as Command;
                match *cmd {
                    command @ (Command::CreateDatabase(..)
                    | Command::DropDatabase(..)
                    | Command::AlterDatabase(..)) => candidate.database_command(command, actor)?,
                    Command::DefaultGrant(owner, schema, recipient, grant) => {
                        candidate.default_grant(actor, &owner, &schema, &recipient, grant)?;
                        "ALTER DEFAULT PRIVILEGES"
                    }
                    Command::Reassign(old, new) => {
                        candidate.reassign(actor, &old, &new)?;
                        "REASSIGN OWNED"
                    }
                    Command::SchemaOwner(n, owner, create) => {
                        candidate.schema_owner(&n, &owner, actor, create)?
                    }
                    Command::ViewOwner(n, owner) => {
                        require_writable_with_path(&n, path, "view")?;
                        if !candidate.views.contains_key(&n.name) {
                            return Err(SqlError::new(
                                "42P01",
                                format!("view \"{n}\" does not exist"),
                            ));
                        }
                        candidate.change_owner(&n.name, &owner, "view", actor)?;
                        "ALTER VIEW"
                    }
                    Command::AddColumn(n, additions, only) => {
                        candidate.require_public_alter_target(&n, context, "table")?;
                        for (col, ty, required) in additions {
                            candidate.check_range_usage(ty, actor)?;
                            candidate.add_column(&n.name, &col, ty, only, actor, notices)?;
                            if required {
                                alter_not_null::execute(
                                    &mut candidate,
                                    n.clone(),
                                    col,
                                    true,
                                    only,
                                    path,
                                )?;
                            }
                        }
                        "ALTER TABLE"
                    }
                    Command::RenameTable(name, new) => {
                        candidate.require_public_alter_target(&name, context, "relation")?;
                        candidate.rename_table(&name.name, new, actor)?;
                        "ALTER TABLE"
                    }
                    Command::RenameColumn(n, old, new, only) => {
                        candidate.require_public_alter_target(&n, context, "table")?;
                        candidate.rename_column(&n.name, &old, &new, only, actor)?;
                        "ALTER TABLE"
                    }
                    Command::DropOwned(roles) => {
                        candidate.drop_owned(actor, roles)?;
                        "DROP OWNED"
                    }
                    Command::TableGrant(g) => candidate.table_grant(g, actor, path)?,
                    Command::RevokeAll(n) => {
                        require_writable_with_path(&n, path, "table")?;
                        candidate.check_relation_owner(actor, &n.name, "table")?;
                        if let Some(entry) = candidate
                            .namespaces
                            .acls
                            .objects
                            .get_mut(&candidate.relation_oids[&n.name])
                        {
                            entry.public_select = false;
                        }
                        "REVOKE"
                    }
                    command => candidate.namespaces.acls.role_command(
                        command,
                        actor,
                        &candidate.database_name,
                    )?,
                }
            }
            Grant(g) => candidate.object_grant(*g, path)?,
            Schema(command) => candidate.schema_command(
                *command,
                self.effective_role(role)?.0,
                context.path_text.unwrap_or("public"),
                notices,
            )?,
            Operator(op) => {
                if matches!(op.action, crate::sql::operator::Action::Drop) {
                    if let Some(schema) = op.schema.as_deref().filter(|s| {
                        !matches!(*s, "public" | "pg_catalog") && self.namespaces.oid(s).is_none()
                    }) {
                        return Err(SqlError::new(
                            "3F000",
                            format!(r#"schema "{schema}" does not exist"#),
                        ));
                    }
                }
                if op.schema.as_deref().is_some_and(|s| s != "public") {
                    return Err(SqlError::new(
                        "0A000",
                        "only public operator creation is supported",
                    ));
                }

                if !path.public_visible(None) {
                    return Err(SqlError::new("0A000", "public schema required"));
                }
                candidate.operator(*op, role.unwrap_or(10))?
            }
            Comparison(name, definition) => {
                if !path.public_visible(None) {
                    return Err(SqlError::new("0A000", "public schema required"));
                }
                if let Some((function, commutator, negator)) = definition {
                    candidate.create_comparison(name, function, commutator, negator)?;
                    "CREATE OPERATOR"
                } else {
                    if candidate
                        .routines
                        .operators
                        .values()
                        .any(|o| o.name == name && o.args == [Type::Int8; 2])
                    {
                        let op = crate::sql::operator::Command {
                            schema: None,
                            name,
                            args: [Type::Int8; 2],
                            action: crate::sql::operator::Action::Drop,
                            warnings: vec![],
                        };
                        candidate.operator(op, actor)?;
                    } else {
                        candidate.drop_comparison(&name)?;
                    }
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
            RenameRole(name, new) => {
                let roles = &mut candidate.namespaces.acls.roles;
                if name == user {
                    return Err(SqlError::new("0A000", "session user cannot be renamed"));
                }
                if new.starts_with("pg_") || matches!(new.as_str(), "public" | "none") {
                    return Err(SqlError::new(
                        "42939",
                        format!("role name \"{new}\" is reserved"),
                    ));
                }
                if new == user || roles.contains_key(&new) {
                    return Err(SqlError::new(
                        "42710",
                        format!("role \"{new}\" already exists"),
                    ));
                }
                let mut target = roles.remove(&name).ok_or_else(|| {
                    SqlError::new("42704", format!("role \"{name}\" does not exist"))
                })?;
                if target
                    .verifier
                    .as_deref()
                    .is_some_and(|v| v.starts_with("md5"))
                {
                    target.verifier = None;
                    notices.push(SqlError::new(
                        "00000",
                        "MD5 password cleared because of role rename",
                    ));
                }
                roles.insert(new, target);
                "ALTER ROLE"
            }
            AlterRole(name, options) => {
                let target = candidate
                    .namespaces
                    .acls
                    .roles
                    .get_mut(&name)
                    .ok_or_else(|| {
                        SqlError::new("42704", format!("role \"{name}\" does not exist"))
                    })?;
                target.apply(&name, *options, context, notices)?;
                "ALTER ROLE"
            }
            CreateRole { name, mut options } => {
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
                let mut role = Role {
                    oid,
                    ..Role::default()
                };
                let memberships = std::mem::take(&mut options.memberships);
                role.apply(&name, *options, context, notices)?;
                let acl = &mut candidate.namespaces.acls;
                acl.roles.insert(name.clone(), role);
                if actor != 10 {
                    let creator = acl.roles.values_mut().find(|r| r.oid == actor).unwrap();
                    creator.memberships.insert(
                        oid,
                        membership::Membership {
                            admin: true,
                            inherit: context.self_grant & 2 != 0,
                            set: context.self_grant & 1 != 0,
                        },
                    );
                }
                for (kind, target) in memberships {
                    let opts = crate::sql::parser::MemberOptions {
                        admin: Some(kind == "admin"),
                        ..Default::default()
                    };
                    if kind == "in" {
                        acl.grant_role(actor, &target, &name, opts)?
                    } else {
                        acl.grant_role(actor, &name, &target, opts)?
                    }
                }

                "CREATE ROLE"
            }
            DropRole(names, missing_ok) => {
                for name in names {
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
                            continue;
                        }
                        return Err(SqlError::new("42704", message));
                    };
                    for r in acl.roles.values_mut() {
                        r.memberships.remove(&role.oid);
                    }
                    let acl = &candidate.namespaces.acls;
                    let mut dependency = Vec::new();
                    dependency.extend(candidate.objects.owned(role.oid));
                    if role.database.is_some() {
                        dependency.push(format!(
                            "privileges for database {}",
                            candidate.database_name
                        ));
                    }
                    for (name, oid) in &candidate.relation_oids {
                        if acl.table_rights.get(oid).is_some_and(|list| {
                            list.iter()
                                .any(|g| g.grantor == role.oid || g.grantee == role.oid)
                        }) {
                            dependency
                                .push(format!("privileges for table {}", regclass::quote(name)));
                        }
                    }
                    for &(creator, schema, recipient) in &acl.defaults {
                        if creator == role.oid || recipient == role.oid {
                            let creator_name = if creator == role.oid {
                                &name
                            } else {
                                acl.roles
                                    .iter()
                                    .find(|(_, r)| r.oid == creator)
                                    .map_or(&name, |(n, _)| n)
                            };
                            let kind = if creator == role.oid {
                                "owner of"
                            } else {
                                "privileges for"
                            };
                            let schema_name = candidate
                                .namespaces
                                .grants()
                                .into_keys()
                                .find(|n| candidate.namespaces.oid(n) == Some(schema))
                                .ok_or_else(|| limit("invalid default grant schema"))?;
                            dependency.push(format!("{kind} default privileges on new relations belonging to role {creator_name} in schema {schema_name}"));
                        }
                    }
                    for schema in candidate.namespaces.grants().into_keys() {
                        if candidate
                            .namespaces
                            .oid(&schema)
                            .is_some_and(|oid| acl.schema_owner(oid) == role.oid)
                        {
                            dependency
                                .push(format!("owner of schema {}", regclass::quote(&schema)));
                        }
                    }
                    for (&oid, &owner) in &acl.owners {
                        if owner != role.oid {
                            continue;
                        }
                        if let Some(f) = candidate.routines.definitions.get(&oid) {
                            let args = f
                                .types()
                                .iter()
                                .map(|t| t.name())
                                .collect::<Vec<_>>()
                                .join(", ");
                            dependency.push(format!(
                                "owner of function {}({args})",
                                regclass::quote(&f.name)
                            ));
                        } else if let Some(t) = candidate.enum_types().definitions.get(&oid) {
                            dependency.push(format!("owner of type {}", regclass::quote(&t.name)));
                        } else if let Some((name, _)) =
                            candidate.relation_oids.iter().find(|(_, id)| **id == oid)
                        {
                            let kind = if candidate.views.contains_key(name) {
                                "view"
                            } else if candidate.sequences.contains_key(name) {
                                "sequence"
                            } else {
                                "table"
                            };
                            dependency.push(format!("owner of {kind} {}", regclass::quote(name)));
                        }
                    }
                    if !dependency.is_empty() {
                        return Err(SqlError::new(
                        "2BP01",
                        format!(
                            "role \"{name}\" cannot be dropped because some objects depend on it"
                        ),
                    )
                    .detail(dependency.join("\n")));
                    }
                    if acl.schema_owners.values().any(|o| *o == role.oid)
                        || candidate.databases.values().any(|db| db.owner == role.oid)
                        || role.database.is_some()
                        || acl.role_rights(role.oid)
                        || candidate
                            .routines
                            .operators
                            .values()
                            .any(|o| o.owner == role.oid)
                    {
                        return Err(SqlError::new(
                            "2BP01",
                            format!(
                                "role \"{name}\" cannot be dropped because some objects depend on it"
                            ),
                        ));
                    }
                    for (n, _) in candidate
                        .sequences
                        .iter()
                        .filter(|(n, _)| acl.owner_id(candidate.relation_oids[*n]) == role.oid)
                    {
                        dependency.push(format!("owner of sequence {}", regclass::quote(n)));
                    }
                    let dependent = dependency
                        .into_iter()
                        .chain(
                            candidate
                                .tables
                                .keys()
                                .filter(|n| acl.owner_id(candidate.relation_oids[*n]) == role.oid)
                                .map(|n| format!("owner of table {}", regclass::quote(n))),
                        )
                        .chain(
                            candidate
                                .views
                                .keys()
                                .filter(|n| acl.owner_id(candidate.relation_oids[*n]) == role.oid)
                                .map(|n| format!("owner of view {}", regclass::quote(n))),
                        )
                        .chain(
                            candidate
                                .namespaces
                                .scoped
                                .iter()
                                .filter(|(_, t)| t.owner == role.oid)
                                .map(|(n, t)| {
                                    if let Some((schema, _)) = n.split_once('\0') {
                                        format!(
                                            "owner of table {}.{}",
                                            regclass::quote(schema),
                                            regclass::quote(&t.name)
                                        )
                                    } else {
                                        format!("owner of schema {}", regclass::quote(n))
                                    }
                                }),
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
                }
                "DROP ROLE"
            }
            RangeOwner(ty, owner) => {
                candidate.change_range_owner(ty, &owner, actor)?;
                "ALTER TYPE"
            }
            RangeUsage(ty, name, grant) => {
                candidate.range_usage(ty, &name, grant, actor)?;
                if grant { "GRANT" } else { "REVOKE" }
            }
            Owner(name, owner) => {
                require_writable_with_path(&name, path, "table")?;
                table_with_path(&candidate, &name, path)?;
                candidate.change_owner(&name.name, &owner, "table", actor)?;
                "ALTER TABLE"
            }
            CreateDomain(name, base, labels, checks) => {
                candidate.create_domain(base, name, path, labels, checks)?;
                "CREATE DOMAIN"
            }
            Large(id, change) => {
                let roles = candidate.namespaces.acls.role_oids();
                candidate.objects.alter(id, actor, change, &roles)?
            }
            AlterDictionary(name, options) => {
                candidate.search.dictionaries.alter(name, options, path)?;
                "ALTER TEXT SEARCH DICTIONARY"
            }
            CreateDictionary(name, options) => {
                candidate.search.dictionaries.create(name, options, path)?;
                "CREATE TEXT SEARCH DICTIONARY"
            }
            DropCatalog(
                crate::sql::parser::administration::CatalogObject::Search {
                    relation: "pg_ts_dict",
                    tag,
                    ..
                },
                ref name,
                _,
            ) if candidate.search.drop_dictionary(name, path)? => tag,
            AlterMapping(name, change) => {
                candidate.search.alter(name, *change, path, notices)?;
                "ALTER TEXT SEARCH CONFIGURATION"
            }
            CopyConfig(name, source) => {
                candidate.search.create(name, source, path)?;
                "CREATE TEXT SEARCH CONFIGURATION"
            }
            DropCatalog(
                crate::sql::parser::administration::CatalogObject::Search {
                    relation: "pg_ts_config",
                    tag,
                    ..
                },
                ref name,
                _,
            ) if candidate.search.drop_copy(name, path) => tag,
            AlterRoutine(change) => candidate.alter_routine(*change, path)?,
            DropCatalog(kind, name, missing) => {
                return self.resolve_drop(kind, name, missing, context, notices);
            }
            DropDomain(name, cascade) => {
                if let Some(schema) = name
                    .schema
                    .as_deref()
                    .filter(|s| self.namespaces.oid(s).is_none())
                {
                    return Err(SqlError::new(
                        "3F000",
                        format!(r#"schema "{schema}" does not exist"#),
                    ));
                }
                candidate.drop_domain(name, path, cascade, notices)?;
                "DROP DOMAIN"
            }
            SecurityLabel(_) => unreachable!(),
        };
        candidate.enum_type_catalog.take();
        candidate.column_catalogs = Default::default();
        candidate.class_catalog.take();
        candidate.validate()?;
        *self = candidate;
        Ok(Output::command(tag))
    }
}

impl Catalog {
    pub(in crate::sql::engine) fn can_create_database(&self, actor: u32) -> bool {
        actor == 10
            || self
                .namespaces
                .acls
                .roles
                .values()
                .any(|role| role.oid == actor && role.create_db)
    }
    pub(in crate::sql::engine) fn database_owner_exists(&self, id: u32) -> bool {
        id == 10
            || self
                .namespaces
                .acls
                .roles
                .values()
                .any(|role| role.oid == id)
    }
}
