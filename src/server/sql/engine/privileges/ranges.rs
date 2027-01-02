//! Range types own the USAGE ACL shared by their multirange and array types.
use super::*;
use crate::sql::ranges::Kind as Range;

fn range_id(ty: Type) -> Option<u32> {
    let ty = match ty {
        Type::Array(element) => element.ty(),
        other => other,
    };
    let kind = match ty {
        Type::Range(kind) => kind,
        Type::MultiRange(kind) => kind.range(),
        _ => return None,
    };
    match kind {
        Range::User(id, _) => Some(id),
        _ => None,
    }
}

impl Catalog {
    fn range_target(&self, ty: Type, alter: bool) -> Result<u32> {
        let Some(id) = range_id(ty) else {
            return Err(SqlError::new(
                "0A000",
                "only user-defined range types are supported here",
            ));
        };
        let d = self
            .enum_types()
            .definitions
            .get(&id)
            .filter(|d| d.range.is_some())
            .ok_or_else(|| SqlError::new("42704", "range type does not exist"))?;
        match ty {
            Type::Range(_) => Ok(id),
            Type::MultiRange(_) if alter => Err(SqlError::new(
                "42809",
                format!(
                    "cannot alter multirange type {}",
                    regclass::quote(&d.companion_name())
                ),
            )
            .hint(format!(
                "You can alter type {}, which will alter the multirange type as well.",
                regclass::quote(&d.name)
            ))),
            Type::MultiRange(_) => Err(SqlError::new(
                "0LP01",
                "cannot set privileges of multirange types",
            )
            .hint("Set the privileges of the range type instead.")),
            _ => Err(SqlError::new("0A000", "unsupported range ownership target")),
        }
    }

    // Temporary columns live outside the durable catalog. Resolve their
    // type identities under the same catalog lock as DROP TYPE.
    pub(in crate::sql) fn check_temporary_range_drop(
        &self,
        local: Option<&Self>,
        statement: &Statement,
        actor: Option<u32>,
    ) -> Result<()> {
        if let (Some(temp), Statement::CastDdl(ddl)) = (local, statement)
            && let crate::sql::base::Ddl::DropType(name, _) = ddl.as_ref()
            && let Some(id) = self
                .enum_types()
                .resolve(name.schema.as_deref(), &name.name)
            && temp
                .tables
                .values()
                .any(|t| t.columns.iter().any(|c| c.ty == Type::Base(id)))
        {
            return Err(SqlError::new(
                "2BP01",
                format!("cannot drop type {name} because other objects depend on it"),
            ));
        }
        let (Some(local), Statement::ChangeEnum(name, crate::sql::parser::EnumChange::Drop)) =
            (local, statement)
        else {
            return Ok(());
        };
        let Some(id) = self
            .enum_types()
            .resolve(name.schema.as_deref(), &name.name)
        else {
            return Ok(());
        };
        let d = &self.enum_types().definitions[&id];
        if d.range.is_none() {
            return Ok(());
        }
        if !self.effective_role(actor)?.1 {
            self.require_range_owner(id, actor.unwrap_or(10))?;
        }
        for (table, t) in &local.tables {
            if let Some(column) = t.columns.iter().find(|c| range_id(c.ty) == Some(id)) {
                let (ty, suffix) = match column.ty {
                    Type::Array(element) => (element.ty(), "[]"),
                    other => (other, ""),
                };
                let label = if matches!(ty, Type::MultiRange(_)) {
                    d.companion_name()
                } else {
                    d.name.clone()
                };
                return Err(SqlError::new(
                    "2BP01",
                    format!("cannot drop type {name} because other objects depend on it"),
                )
                .detail(format!(
                    "column {} of table {table} depends on type {label}{suffix}",
                    column.name
                ))
                .hint("Use DROP ... CASCADE to drop the dependent objects too."));
            }
        }
        Ok(())
    }

    pub(super) fn check_drop_range(&self, name: &RelationName, actor: u32) -> Result<()> {
        let id = self
            .enum_types()
            .resolve(name.schema.as_deref(), &name.name)
            .filter(|id| self.enum_types().definitions[id].range.is_some())
            .ok_or_else(|| {
                SqlError::new(
                    "0A000",
                    "only range type drops are supported under SET ROLE",
                )
            })?;
        self.require_range_owner(id, actor)
    }

    fn require_range_owner(&self, id: u32, actor: u32) -> Result<()> {
        let acl = &self.namespaces.acls;
        if !acl.inherits(actor, acl.owner_id(id)) {
            let name = &self.enum_types().definitions[&id].name;
            return Err(SqlError::new(
                "42501",
                format!("must be owner of type {}", regclass::quote(name)),
            ));
        }
        Ok(())
    }

    pub(super) fn change_range_owner(&mut self, ty: Type, new: &str, actor: u32) -> Result<()> {
        let id = self.range_target(ty, true)?;
        let owner = self.resolve_role(self.namespaces.acls.owner(), new)?;
        self.require_range_owner(id, actor)?;
        let acl = &self.namespaces.acls;
        let previous = acl.owner_id(id);
        if previous == owner {
            return Ok(());
        }
        if !acl.can_set(actor, owner) {
            return Err(SqlError::new(
                "42501",
                format!("must be able to SET ROLE \"{new}\""),
            ));
        }
        if actor != 10 && !acl.schema_create(owner, "public", &self.namespaces) {
            return Err(SqlError::new(
                "42501",
                "permission denied for schema public",
            ));
        }
        self.namespaces.acls.transfer_usage(id, previous, owner);
        self.namespaces.acls.own(id, owner);
        Ok(())
    }

    pub(super) fn range_usage(
        &mut self,
        ty: Type,
        name: &str,
        grant: bool,
        actor: u32,
    ) -> Result<()> {
        let id = self.range_target(ty, false)?;
        let recipient = if name == "public" {
            0
        } else {
            self.resolve_role(self.namespaces.acls.owner(), name)?
        };
        let owner = self.namespaces.acls.owner_id(id);
        if !self.namespaces.acls.inherits(actor, owner) {
            self.check_range_usage(ty, actor)?;
            return Err(SqlError::new("0A000", "range grants require ownership"));
        }
        // Default rights include PUBLIC and the owner. Ownership itself
        // continues to confer the grant option after USAGE is revoked.
        let rights = self
            .namespaces
            .acls
            .rights
            .entry(id)
            .or_insert_with(|| BTreeSet::from([0, owner]));
        if grant {
            rights.insert(recipient);
        } else {
            rights.remove(&recipient);
        }
        Ok(())
    }

    pub(in crate::sql::engine) fn check_range_usage(&self, ty: Type, actor: u32) -> Result<()> {
        let Some(id) = range_id(ty) else {
            return Ok(());
        };
        let acl = &self.namespaces.acls;
        if let Some(grants) = acl.rights.get(&id) {
            if !grants.contains(&0)
                && !grants.iter().any(|&role| acl.inherits(actor, role))
                && !self.effective_role(Some(actor))?.1
            {
                let d = self
                    .enum_types()
                    .definitions
                    .get(&id)
                    .ok_or_else(|| SqlError::new("42704", "range type does not exist"))?;
                let name = if matches!(ty, Type::MultiRange(_))
                    || matches!(ty,Type::Array(element) if matches!(element.ty(),Type::MultiRange(_)))
                {
                    d.companion_name()
                } else {
                    d.name.clone()
                };
                return Err(SqlError::new(
                    "42501",
                    format!("permission denied for type {name}"),
                ));
            }
        }
        Ok(())
    }
}

impl Privileges {
    pub(super) fn transfer_usage(&mut self, id: u32, old: u32, new: u32) {
        if let Some(roles) = self.rights.get_mut(&id) {
            if roles.remove(&old) {
                roles.insert(new);
            }
        }
    }

    pub(in crate::sql::engine) fn range_acl(&self, id: u32) -> Value {
        let Some(grants) = self.rights.get(&id) else {
            return Value::Null;
        };
        if grants.is_empty() {
            return Value::Text("{}".into());
        }
        let role_name = |id| {
            if id == 0 {
                return String::new();
            }
            let name = self
                .roles
                .iter()
                .find_map(|(name, r)| (r.oid == id).then_some(name.as_str()))
                .unwrap_or_else(|| self.owner());
            role(name)
        };
        let owner = role_name(self.owner_id(id));
        acl(grants
            .iter()
            .map(|&id| format!("{}=U/{owner}", role_name(id)))
            .collect())
    }
}
