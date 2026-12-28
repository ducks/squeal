use super::*;
use crate::sql::parser::RoleOptions;

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::sql::engine::privileges) struct Membership {
    pub admin: bool,
    pub inherit: bool,
    pub set: bool,
}

use crate::sql::parser::{MemberOptions as Options, RoleCommand};
impl Privileges {
    fn member_of(&self, member: u32, target: u32, allow: fn(&Membership) -> bool) -> bool {
        let mut todo = vec![member];
        let mut seen = BTreeSet::new();
        while let Some(next) = todo.pop() {
            if next == target {
                return true;
            }
            if !seen.insert(next) {
                continue;
            }
            if let Some(r) = self.roles.values().find(|r| r.oid == next) {
                todo.extend(
                    r.memberships
                        .iter()
                        .filter(|(_, opt)| allow(opt))
                        .map(|(&oid, _)| oid),
                );
            }
        }
        false
    }
    pub(in crate::sql::engine) fn inherits(&self, member: u32, target: u32) -> bool {
        member == 10 || self.member_of(member, target, |m| m.inherit)
    }
    pub(in crate::sql::engine) fn can_set(&self, member: u32, target: u32) -> bool {
        member == 10 || self.member_of(member, target, |m| m.set)
    }
    fn administers(&self, member: u32, target: u32, inherited: bool) -> bool {
        member == 10
            || self.roles.values().any(|r| {
                r.memberships.get(&target).is_some_and(|m| m.admin)
                    && if inherited {
                        self.inherits(member, r.oid)
                    } else {
                        self.member_of(member, r.oid, |_| true)
                    }
            })
    }
    pub(super) fn require_admin(&self, actor: &Role, target: &str, op: &str) -> Result<()> {
        let Some(role) = self.roles.get(target) else {
            return Ok(());
        };
        let denied = || SqlError::new("42501", format!("permission denied to {op} role"));
        if role.superuser {
            return Err(denied().detail(format!("Only roles with the SUPERUSER attribute may {op} roles with the SUPERUSER attribute.")));
        }
        if !actor.create_role || !self.administers(actor.oid, role.oid, false) {
            if op == "comment" {
                return Err(SqlError::new("42501", "permission denied").detail(format!(
                    "The current user must have the ADMIN option on role \"{target}\"."
                )));
            }
            return Err(denied().detail(format!("Only roles with the CREATEROLE attribute and the ADMIN option on role \"{target}\" may {op} this role.")));
        }
        Ok(())
    }
    pub(super) fn role_change(&self, actor: &Role, opts: &RoleOptions, create: bool) -> Result<()> {
        let operation = if create { "create" } else { "alter" };
        let denied = || SqlError::new("42501", format!("permission denied to {operation} role"));
        if !actor.create_role {
            return Err(
                denied().detail("Only roles with the CREATEROLE attribute may create roles.")
            );
        }
        for (attr, changed, has) in [
            ("SUPERUSER", opts.superuser, false),
            ("REPLICATION", opts.replication, actor.replication),
            ("BYPASSRLS", opts.bypass_rls, actor.bypass_rls),
            ("CREATEDB", opts.create_db, actor.create_db),
        ] {
            if !has && changed.is_some_and(|v| !create || v) {
                let action = if create {
                    "create roles with"
                } else {
                    "change"
                };
                return Err(denied().detail(format!(
                    "Only roles with the {attr} attribute may {action} the {attr} attribute."
                )));
            }
        }
        Ok(())
    }
    pub(super) fn grant_role(
        &mut self,
        actor: u32,
        role: &str,
        member: &str,
        opts: Options,
    ) -> Result<()> {
        if role == "pg_database_owner" {
            return Err(SqlError::new(
                "0LP01",
                "role \"pg_database_owner\" cannot have explicit members",
            ));
        }
        let target = self.roles.get(role);
        let denied = || {
            SqlError::new(
                "42501",
                format!("permission denied to grant role \"{role}\""),
            )
        };
        if actor != 10 {
            if target.is_some_and(|r| r.superuser) {
                return Err(denied().detail("Only roles with the SUPERUSER attribute may grant roles with the SUPERUSER attribute."));
            }
            if !target.is_some_and(|r| self.administers(actor, r.oid, true)) {
                return Err(denied().detail(format!(
                    "Only roles with the ADMIN option on role \"{role}\" may grant this role."
                )));
            }
        }
        let id = target
            .ok_or_else(|| SqlError::new("42704", format!("role \"{role}\" does not exist")))?
            .oid;
        let member_id = self
            .roles
            .get(member)
            .ok_or_else(|| SqlError::new("42704", format!("role \"{member}\" does not exist")))?
            .oid;
        if self.member_of(id, member_id, |_| true) {
            return Err(SqlError::new(
                "0LP01",
                format!("role \"{role}\" is a member of role \"{member}\""),
            ));
        }
        let r = self.roles.get_mut(member).unwrap();
        let grant = r.memberships.entry(id).or_insert(Membership {
            admin: false,
            inherit: !r.no_inherit,
            set: true,
        });
        if let Some(v) = opts.admin {
            grant.admin = v
        }
        if let Some(v) = opts.inherit {
            grant.inherit = v
        }
        if let Some(v) = opts.set {
            grant.set = v
        }
        Ok(())
    }
}

impl Privileges {
    pub(in crate::sql::engine) fn comments(&self) -> BTreeMap<u32, String> {
        self.roles
            .values()
            .filter_map(|r| r.comment.clone().map(|c| (r.oid, c)))
            .collect()
    }
    pub(super) fn membership_valid(&self, ids: &BTreeSet<u32>) -> bool {
        self.roles.values().all(|r| {
            r.connections.is_none_or(|n| n >= -1)
                && r.comment
                    .as_ref()
                    .is_none_or(|s| s.len() <= 8192 && !s.contains('\0'))
                && r.database
                    .is_none_or(|(id, _)| id == 10 || ids.contains(&id))
                && r.memberships
                    .keys()
                    .all(|target| ids.contains(target) && !self.member_of(*target, r.oid, |_| true))
        })
    }
    pub(super) fn permitted(&self, actor: u32, cmd: &Administration) -> Result<()> {
        use Administration::*;
        let r = self
            .roles
            .values()
            .find(|r| r.oid == actor)
            .ok_or_else(|| SqlError::new("42704", "unknown current role"))?;
        match cmd {
            CreateRole { options, .. } => self.role_change(r, options, true),
            AlterRole(name, opts)
                if opts.search_path.is_some()
                    && self
                        .roles
                        .get(name)
                        .is_some_and(|target| target.oid == actor) =>
            {
                Ok(())
            }
            AlterRole(name, opts) => {
                self.require_admin(r, name, "alter")?;
                self.role_change(r, opts, false)
            }
            RenameRole(name, _) => self.require_admin(r, name, "rename"),
            DropRole(name, _) => {
                if self.roles.get(name).is_some_and(|t| t.oid == actor) {
                    return Err(SqlError::new("55006", "current user cannot be dropped"));
                }
                self.require_admin(r, name, "drop")
            }
            Owner(..) => Ok(()),
            RoleCommand(command) => match command.as_ref() {
                crate::sql::parser::RoleCommand::Comment(name, _) => {
                    self.require_admin(r, name, "comment")
                }
                _ => Ok(()),
            },
            _ => Err(SqlError::new(
                "0A000",
                "administration requires the bootstrap user",
            )),
        }
    }
    pub(in crate::sql::engine) fn database_create(&self, actor: u32) -> bool {
        actor == 10
            || self
                .roles
                .values()
                .any(|r| r.database.is_some() && self.inherits(actor, r.oid))
    }
    pub(super) fn role_command(
        &mut self,
        cmd: RoleCommand,
        actor: u32,
        db: &str,
    ) -> Result<&'static str> {
        let missing = |n: &str| SqlError::new("42704", format!("role \"{n}\" does not exist"));
        match cmd {
            RoleCommand::Reassign(..)
            | RoleCommand::SchemaOwner(..)
            | RoleCommand::AddColumn(..)
            | RoleCommand::ViewOwner(..)
            | RoleCommand::DefaultGrant(..)
            | RoleCommand::DropOwned(_)
            | RoleCommand::TableGrant(_)
            | RoleCommand::RevokeAll(..) => {
                Err(SqlError::new("XX000", "object command requires a catalog"))
            }
            RoleCommand::Comment(n, comment) => {
                if comment.as_ref().is_some_and(|c| c.len() > 8192) {
                    return Err(limit("role comment limit exceeded"));
                }
                self.roles.get_mut(&n).ok_or_else(|| missing(&n))?.comment = comment;
                Ok("COMMENT")
            }
            RoleCommand::Grant(n, member, opts) => {
                self.grant_role(actor, &n, &member, opts)?;
                Ok("GRANT ROLE")
            }
            RoleCommand::RevokeInherit(n, member) => {
                let id = self.roles.get(&n).ok_or_else(|| missing(&n))?.oid;
                if !self.administers(actor, id, true) {
                    return Err(SqlError::new("42501", "permission denied to revoke role"));
                }
                let target = self
                    .roles
                    .get_mut(&member)
                    .ok_or_else(|| missing(&member))?;
                let entry = target
                    .memberships
                    .get_mut(&id)
                    .ok_or_else(|| SqlError::new("0A000", "no direct membership"))?;
                entry.inherit = false;
                Ok("REVOKE ROLE")
            }
            RoleCommand::CreateDatabase(name) => {
                if actor != 10 && !self.roles.values().any(|r| r.oid == actor && r.create_db) {
                    return Err(SqlError::new(
                        "42501",
                        "permission denied to create database",
                    ));
                }
                Err(SqlError::new(
                    "0A000",
                    format!("dynamic database creation is unsupported: {name}"),
                ))
            }
            RoleCommand::Database(database, name, grant, option) => {
                if db != database {
                    return Err(SqlError::new(
                        "3D000",
                        format!("database \"{database}\" does not exist"),
                    ));
                }
                let target = self.roles.get(&name).ok_or_else(|| missing(&name))?;
                if actor != 10
                    && !self
                        .roles
                        .values()
                        .any(|r| r.oid == actor && r.database.is_some_and(|(_, opt)| opt))
                {
                    return Err(SqlError::new(
                        "42501",
                        format!("permission denied for database {database}"),
                    ));
                }
                let id = target.oid;
                if target
                    .database
                    .is_some_and(|(grantor, _)| actor != 10 && grantor != actor)
                {
                    return Err(SqlError::new(
                        "0A000",
                        "multiple database grantors are unsupported",
                    ));
                }
                if grant {
                    if actor == id {
                        return Err(SqlError::new("0A000", "self grant is unsupported"));
                    }
                    let keep = target.database.is_some_and(|(_, can)| can);
                    self.roles.get_mut(&name).unwrap().database = Some((actor, option || keep));
                    Ok("GRANT")
                } else {
                    let mut cascade = vec![id];
                    while let Some(id) = cascade.pop() {
                        for r in self.roles.values_mut() {
                            if r.database.is_some_and(|(grantor, _)| grantor == id) {
                                if !option {
                                    return Err(SqlError::new(
                                        "2BP01",
                                        "dependent privileges exist",
                                    ));
                                }
                                cascade.push(r.oid);
                                r.database = None;
                            }
                        }
                    }
                    self.roles.get_mut(&name).unwrap().database = None;
                    Ok("REVOKE")
                }
            }
        }
    }
}
