use super::*;
use crate::sql::parser::{RoleCommand, administration::DatabaseChange};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub(super) oid: u32,
    pub(super) owner: u32,
    pub(super) space: Option<u32>,
    pub(super) connections: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) acl: Option<String>,
}

impl Catalog {
    pub(super) fn validate_databases(&self) -> Result<()> {
        let mut ids = BTreeSet::new();
        if self
            .databases
            .values()
            .filter_map(|db| db.acl.as_ref())
            .map(String::len)
            .sum::<usize>()
            > 16 * 1024 * 1024
            || self.databases.len() > 128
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
                        acl: None,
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

pub(super) fn replace_acl(
    catalog: &mut Catalog,
    (value, predicate): (crate::sql::parser::Expr, crate::sql::parser::Expr),
    context: EvaluationContext,
) -> Result<Output> {
    if !catalog.effective_role(context.role_oid)?.1 {
        return Err(SqlError::new(
            "42501",
            "permission denied for table pg_database",
        ));
    }
    let table = catalog
        .column_catalogs
        .get("pg_database", catalog)
        .expect("registered catalog")?;
    let names = catalog.relation_names();
    let context = context.with_relations(&names);
    let predicate = bind::boolean_expr(bind::bind_with_context(
        &predicate,
        &table.columns,
        context.into(),
    )?)?;
    let assignment = bind::bind_with_context(&value, &table.columns, context.into())?;
    if assignment.ty != Type::AclArray
        && !matches!(assignment.kind, bind::Kind::Literal(Value::Null))
    {
        return Err(SqlError::new("42804", "datacl requires an ACL array"));
    }
    let mut updates = Vec::new();
    let mut bytes = 0;
    for row in &table.rows {
        if bind::evaluate(&predicate, row, &[], context)? != Value::Bool(true) {
            continue;
        }
        let Value::Text(name) = &row[1] else {
            unreachable!()
        };
        if !catalog.databases.contains_key(name) {
            return Err(SqlError::new(
                "0A000",
                "cannot modify ACLs of startup databases",
            ));
        }
        let acl = match bind::evaluate(&assignment, row, &[], context)? {
            Value::Text(text) => {
                bytes += text.len();
                if bytes > 16 * 1024 * 1024 {
                    return Err(limit("ACL update too large"));
                }
                Some(text)
            }
            Value::Null => None,
            _ => return Err(SqlError::new("42804", "invalid ACL array")),
        };
        updates.push((name.clone(), acl));
    }
    let count = updates.len();
    let mut staged = catalog.clone();
    for (name, acl) in updates {
        staged
            .databases
            .get_mut(&name)
            .expect("matched database")
            .acl = acl;
    }
    staged.column_catalogs = Default::default();
    staged.validate()?;
    *catalog = staged;
    Ok(Output::command(format!("UPDATE {count}")))
}
