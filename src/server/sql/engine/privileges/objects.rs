use super::*;
use crate::sql::{
    SearchPath,
    operator::{Action, Command, Grant, Target, args},
};

impl Privileges {
    pub(in crate::sql::engine) fn restricted(&self) -> BTreeMap<u32, BTreeSet<u32>> {
        let supers = self.superusers();
        self.rights
            .iter()
            .filter(|(_, r)| !r.contains(&0))
            .map(|(oid, r)| (*oid, r.iter().chain(&supers).copied().collect()))
            .collect()
    }

    pub(in crate::sql::engine) fn move_owner(&mut self, old: u32, new: u32) {
        if let Some(owner) = self.owners.remove(&old) {
            self.owners.insert(new, owner);
        }
    }
    pub(in crate::sql::engine) fn remove_rights(&mut self, oid: u32) {
        self.owners.remove(&oid);
        self.rights.remove(&oid);
    }
    pub(super) fn role_rights(&self, id: u32) -> bool {
        self.rights
            .values()
            .chain(self.updates.values())
            .any(|r| r.contains(&id))
            || self.schema_rights.values().any(|r| r.contains_key(&id))
    }
    pub(super) fn validate_rights(&self, c: &Catalog) -> Result<()> {
        let roles = self.role_oids().into_values().collect::<BTreeSet<_>>();
        if c.routines
            .operators
            .values()
            .any(|o| !roles.contains(&o.owner))
            || self.updates.iter().any(|(oid, r)| {
                !c.relation_oids.iter().any(|(n, id)| {
                    id == oid && (c.tables.contains_key(n) || c.views.contains_key(n))
                }) || r.is_empty()
                    || r.iter().any(|id| !roles.contains(id))
            })
            || self.rights.iter().any(|(id, r)| {
                (!c.routines.definitions.contains_key(id)
                    && c.enum_types().definition(*id).is_none()
                    && c.enum_types()
                        .definitions
                        .get(id)
                        .is_none_or(|d| d.range.is_none())
                    && !c.enum_types().base.composites.contains_key(id))
                    || r.iter().any(|n| *n != 0 && !roles.contains(n))
            })
            || self.schema_rights.iter().any(|(id, r)| {
                !c.namespaces
                    .grants()
                    .keys()
                    .any(|n| c.namespaces.oid(n) == Some(*id))
                    || r.iter()
                        .any(|(role, grant)| !roles.contains(role) || !(1..=3).contains(grant))
            })
        {
            return Err(limit("invalid object privilege metadata"));
        }
        Ok(())
    }
    pub(in crate::sql::engine) fn may_lock(&self, actor: u32, oid: u32, mode: &str) -> bool {
        self.table_lock(actor, oid, mode)
            || self
                .updates
                .get(&oid)
                .is_some_and(|s| s.iter().any(|id| self.inherits(actor, *id)))
            || (mode == "AccessShareLock"
                && self.objects.get(&oid).is_some_and(|g| g.public_select))
    }
    pub(in crate::sql::engine) fn may_execute(&self, actor: u32, id: u32) -> bool {
        actor == 10
            || self.superusers().contains(&actor)
            || self.inherits(actor, self.owner_id(id))
            || self
                .rights
                .get(&id)
                .is_none_or(|r| r.contains(&0) || r.iter().any(|role| self.inherits(actor, *role)))
    }
    fn check(&self, id: u32, role: u32, object: &str, name: &str) -> Result<()> {
        if self
            .rights
            .get(&id)
            .is_some_and(|r| !r.contains(&0) && !r.contains(&role))
        {
            return Err(SqlError::new(
                "42501",
                format!("permission denied for {object} {name}"),
            ));
        }
        Ok(())
    }
}
impl Catalog {
    pub(super) fn object_grant(&mut self, grant: Grant, path: SearchPath) -> Result<&'static str> {
        let tag = if grant.grant { "GRANT" } else { "REVOKE" };
        let role = if grant.role == "public" {
            0
        } else {
            self.resolve_role(self.namespaces.acls.owner(), &grant.role)?
        };
        if role == 10 {
            return Err(SqlError::new(
                "0A000",
                "owner privilege changes are unsupported",
            ));
        }
        let id = match grant.object {
            Target::Update(name) => {
                require_writable_with_path(&name, path, "relation")?;
                if !self.tables.contains_key(&name.name) && !self.views.contains_key(&name.name) {
                    return Err(SqlError::new(
                        "42P01",
                        format!("relation \"{name}\" does not exist"),
                    ));
                }
                let oid = self.relation_oids[&name.name];
                if role == 0 || self.relation_owner(oid) != 10 {
                    return Err(SqlError::new(
                        "0A000",
                        "UPDATE grants require named roles and bootstrap-owned relations",
                    ));
                }
                let rights = &mut self.namespaces.acls.updates;
                if grant.grant {
                    rights.entry(oid).or_default().insert(role);
                } else if let Some(roles) = rights.get_mut(&oid) {
                    roles.remove(&role);
                    if roles.is_empty() {
                        rights.remove(&oid);
                    }
                }
                self.class_catalog.take();
                return Ok(tag);
            }
            Target::Schema(name, flags) => {
                let oid = self.namespaces.oid(&name).ok_or_else(|| {
                    SqlError::new("3F000", format!("schema \"{name}\" does not exist"))
                })?;
                let map = &mut self.namespaces.acls.schema_rights;
                let roles = map.entry(oid).or_default();
                let entry = roles.entry(role).or_default();
                if grant.grant {
                    *entry |= flags
                } else {
                    *entry &= !flags
                }
                if *entry == 0 {
                    roles.remove(&role);
                }
                if roles.is_empty() {
                    map.remove(&oid);
                }
                return Ok(tag);
            }
            Target::Type(Type::Enum(id) | Type::Composite(id)) => id,
            Target::Type(_) => {
                return Err(SqlError::new(
                    "0A000",
                    "only enum and composite usage rights supported",
                ));
            }
            Target::Routine(n, types, procedure) => {
                let schema = self.function_schema(&n, path)?;
                let kind = if procedure { "procedure" } else { "function" };
                let id = self
                    .function_oid(&schema, &n.name, &types)
                    .ok_or_else(|| SqlError::new("42883", format!("{kind} {n} does not exist")))?;
                if self.routines.definitions[&id]
                    .sql
                    .as_ref()
                    .is_some_and(|s| s.procedure)
                    != procedure
                {
                    return Err(SqlError::new("42809", format!("{n} is not a {kind}")));
                }
                id
            }
        };
        // Both USAGE on user types and EXECUTE on functions default to PUBLIC.
        let map = &mut self.namespaces.acls.rights;
        let rights = map.entry(id).or_insert_with(|| BTreeSet::from([0]));
        if grant.grant {
            rights.insert(role);
        } else {
            rights.remove(&role);
        }
        if *rights == BTreeSet::from([0]) {
            map.remove(&id);
        }
        Ok(tag)
    }
    pub(super) fn check_operator_permissions(&self, op: &Command, role: u32) -> Result<()> {
        if self
            .routines
            .operators
            .values()
            .any(|o| o.name == op.name && o.args == op.args && o.owner != role)
        {
            return Err(SqlError::new(
                "42501",
                format!("must be owner of operator {}", op.name),
            ));
        }
        if let Action::Create(_, opts) | Action::Alter(opts) = &op.action {
            if opts.negator.is_some()
                || opts.commutator.is_some()
                || opts.restrict.is_some()
                || opts.join.is_some()
            {
                return Err(SqlError::new(
                    "0A000",
                    "operator links and planner functions require a superuser",
                ));
            }
        }
        let Action::Create(function, _) = &op.action else {
            return Ok(());
        };
        let acl = &self.namespaces.acls;
        let schema = op.schema.as_deref().unwrap_or("public");
        let namespace = self
            .namespaces
            .oid(schema)
            .ok_or_else(|| SqlError::new("3F000", format!("schema \"{schema}\" does not exist")))?;
        let public = self
            .namespaces
            .grants()
            .get(schema)
            .copied()
            .unwrap_or_default();
        let direct = acl
            .schema_rights
            .get(&namespace)
            .and_then(|r| r.get(&role))
            .copied()
            .unwrap_or_default();
        if (public | direct) & 2 == 0 {
            return Err(SqlError::new(
                "42501",
                format!("permission denied for schema {schema}"),
            ));
        }
        let check_type = |ty| {
            if let Type::Enum(id) = ty {
                let d = self
                    .enum_types()
                    .definition(id)
                    .ok_or_else(|| SqlError::new("42704", "missing enum type"))?;
                acl.check(id, role, "type", &d.name)?
            }
            Ok(())
        };
        for ty in args(&op.args) {
            check_type(*ty)?
        }
        if let Some(id) = self
            .routines
            .resolve_signature("public", function, args(&op.args))
        {
            acl.check(id, role, "function", function)?;
            if let Some(sig) = &self.routines.definitions[&id].sql {
                check_type(sig.result)?
            }
        }
        Ok(())
    }
}
