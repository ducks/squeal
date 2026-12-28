use super::*;
use crate::sql::parser::{RoleCommand, administration::DatabaseChange};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub(super) oid: u32,
    pub(super) owner: u32,
    pub(super) space: Option<u32>,
    pub(super) connections: i32,
}

impl Catalog {
    pub(super) fn validate_databases(&self) -> Result<()> {
        let mut ids = BTreeSet::new();
        if self.databases.len() > 128
            || self.databases.iter().any(|(name, db)| {
                name.is_empty()
                    || name.len() > 63
                    || name.contains('\0')
                    || !ids.insert(db.oid)
                    || !self.database_owner_exists(db.owner)
                    || db.connections < -1
                    || db.space.is_some_and(|id| !self.spaces.contains(id))
            })
        {
            return Err(limit("invalid stored database definitions"));
        }
        Ok(())
    }
    fn available_database_name(&self, name: &str) -> Result<()> {
        if name == self.database_name
            || matches!(name, "postgres" | "template0" | "template1")
            || self.databases.contains_key(name)
        {
            return Err(SqlError::new(
                "42P04",
                format!("database \"{name}\" already exists"),
            ));
        }
        Ok(())
    }
    pub(super) fn database_command(
        &mut self,
        command: RoleCommand,
        actor: u32,
    ) -> Result<&'static str> {
        use DatabaseChange::*;
        use RoleCommand::*;
        let (name, change) = match command {
            CreateDatabase(name) => {
                if !self.can_create_database(actor) {
                    return Err(SqlError::new(
                        "42501",
                        "permission denied to create database",
                    ));
                }
                self.available_database_name(&name)?;
                let oid = self.reserve_relation_oid()?;
                self.databases.insert(
                    name,
                    Entry {
                        oid,
                        owner: actor,
                        connections: -1,
                        space: None,
                    },
                );
                return Ok("CREATE DATABASE");
            }
            AlterDatabase(name, change) => (name, Some(change)),
            DropDatabase(name) => (name, None),
            _ => return Err(SqlError::new("XX000", "invalid database command")),
        };
        let mut entry = self
            .databases
            .remove(&name)
            .ok_or_else(|| SqlError::new("3D000", format!("database \"{name}\" does not exist")))?;
        let acl = &self.namespaces.acls;
        if !acl.inherits(actor, entry.owner) {
            return Err(SqlError::new(
                "42501",
                format!("must be owner of database {name}"),
            ));
        }
        let mut dest = name;
        match change {
            None => return Ok("DROP DATABASE"),
            Some(Rename(new)) => {
                if !self.can_create_database(actor) {
                    return Err(SqlError::new(
                        "42501",
                        "permission denied to rename database",
                    ));
                }
                self.available_database_name(&new)?;
                dest = new;
            }
            Some(Owner(new)) => {
                let target = self.resolve_role(acl.owner(), &new)?;
                if entry.owner != target {
                    if !acl.can_set(actor, target) {
                        return Err(SqlError::new(
                            "42501",
                            format!("must be able to SET ROLE \"{new}\""),
                        ));
                    }
                    if !self.can_create_database(actor) {
                        return Err(SqlError::new(
                            "42501",
                            "permission denied to change owner of database",
                        ));
                    }
                    entry.owner = target;
                }
            }
            Some(Space(space)) => {
                if actor != 10 && space.is_some() {
                    return Err(SqlError::new("42501", "permission denied for tablespace"));
                }
                entry.space = self.spaces.resolve(space.as_deref())?;
            }
            Some(Connections(n)) => entry.connections = n,
        }
        self.databases.insert(dest, entry);
        Ok("ALTER DATABASE")
    }
}
