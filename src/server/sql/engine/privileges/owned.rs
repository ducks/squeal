use super::*;

impl Catalog {
    pub(in crate::sql::engine) fn check_relation_owner(
        &self,
        actor: u32,
        name: &str,
        kind: &str,
    ) -> Result<()> {
        let oid =
            self.relation_oids.get(name).copied().ok_or_else(|| {
                SqlError::new("42P01", format!("relation \"{name}\" does not exist"))
            })?;
        if !self
            .namespaces
            .acls
            .inherits(actor, self.relation_owner(oid))
        {
            return Err(SqlError::new(
                "42501",
                format!("must be owner of {kind} {name}"),
            ));
        }
        Ok(())
    }
    pub(in crate::sql::engine) fn authorize_ddl(
        &self,
        statement: &Statement,
        actor: u32,
    ) -> Result<()> {
        use Statement::*;
        if self.effective_role(Some(actor))?.1 {
            return Ok(());
        }
        if let ReindexTable(name, false, _) | HashMaintenance(name, None) = statement
            && name.schema.as_deref() == Some("pg_toast")
        {
            if !self
                .namespaces
                .acls
                .schema_privilege(actor, "pg_toast", &self.namespaces, 1)
            {
                let mut error = SqlError::new("42501", "permission denied for schema pg_toast");
                error.position = name.position;
                return Err(error);
            }
            let index = matches!(statement, HashMaintenance(..));
            let suffix = if index { "_index" } else { "" };
            if crate::sql::regclass::bootstrap::TOAST
                .iter()
                .any(|(id, _)| name.name == format!("pg_toast_{id}{suffix}"))
            {
                let kind = if index { "index" } else { "table" };
                return Err(SqlError::new(
                    "42501",
                    format!("permission denied for {kind} {}", name.name),
                ));
            }
        }
        if let CreateRange(_, spec) = statement {
            if let Some(schema) = spec.companion.as_ref().and_then(|c| c.schema.as_deref()) {
                if self.namespaces.oid(schema).is_none() {
                    return Err(SqlError::new(
                        "3F000",
                        format!(r#"schema "{schema}" does not exist"#),
                    ));
                }
                if !self
                    .namespaces
                    .acls
                    .schema_create(actor, schema, &self.namespaces)
                {
                    return Err(SqlError::new(
                        "42501",
                        format!("permission denied for schema {schema}"),
                    ));
                }
            }
        }
        if let CreateRange(
            _,
            crate::sql::parser::RangeSpec {
                definition: crate::sql::ranges::Definition::Int4Composite(id, _),
                ..
            },
        ) = statement
        {
            let acl = &self.namespaces.acls;
            if !acl.inherits(actor, acl.owner_id(*id))
                && acl.rights.get(id).is_some_and(|roles| {
                    !roles.contains(&0) && !roles.iter().any(|role| acl.inherits(actor, *role))
                })
            {
                let name = &self
                    .enum_types()
                    .definitions
                    .get(id)
                    .ok_or_else(|| limit("missing range subtype"))?
                    .name;
                return Err(SqlError::new(
                    "42501",
                    format!("permission denied for type {name}"),
                ));
            }
        }
        if let CastDdl(ddl) = statement {
            use crate::sql::base::Ddl;
            if let Ddl::Composite(name, _) = ddl.as_ref() {
                let schema = name.schema.as_deref().unwrap_or("public");
                if !self
                    .namespaces
                    .acls
                    .schema_create(actor, schema, &self.namespaces)
                {
                    return Err(SqlError::new(
                        "42501",
                        format!("permission denied for schema {schema}"),
                    ));
                }
                return Ok(());
            }
            if let Ddl::DropType(name, _)
            | Ddl::CommentType(name, _)
            | Ddl::AddAttribute(name, _, _)
            | Ddl::AlterAttribute(name, _, _) = ddl.as_ref()
            {
                let schema = name.schema.as_deref().unwrap_or("public");
                let acl = &self.namespaces.acls;
                if !acl.schema_privilege(actor, schema, &self.namespaces, 1) {
                    return Err(SqlError::new(
                        "42501",
                        format!("permission denied for schema {schema}"),
                    ));
                }
                let id = self
                    .enum_types()
                    .resolve(name.schema.as_deref(), &name.name)
                    .filter(|id| self.enum_types().base.composites.contains_key(id))
                    .ok_or_else(|| {
                        SqlError::new("0A000", "SET ROLE only supports dropping composite types")
                    })?;
                if !acl.inherits(actor, acl.owner_id(id)) {
                    return Err(SqlError::new(
                        "42501",
                        format!("must be owner of type {name}"),
                    ));
                }
            }
        }
        if matches!(
            statement,
            CreateFunction(..) | CreateEnum(..) | CreateRange(..)
        ) {
            if !self
                .namespaces
                .acls
                .schema_create(actor, "public", &self.namespaces)
            {
                return Err(SqlError::new(
                    "42501",
                    "permission denied for schema public",
                ));
            }
            return Ok(());
        }
        match statement {
            Create(name, ..) | CreateSequence(name, ..) | CreateView(name, ..)
                if name.schema.as_deref() != Some("pg_temp") =>
            {
                let schema = if let Some((id, _)) = scoped::unpack(&name.name) {
                    self.namespaces
                        .grants()
                        .into_keys()
                        .find(|n| self.namespaces.oid(n) == Some(id))
                        .ok_or_else(|| limit("missing schema"))?
                } else {
                    "public".into()
                };
                if !self
                    .namespaces
                    .acls
                    .schema_create(actor, &schema, &self.namespaces)
                {
                    return Err(SqlError::new(
                        "42501",
                        format!("permission denied for schema {schema}"),
                    ));
                }
                if self.relation_oids.contains_key(&name.name) {
                    self.check_relation_owner(actor, &name.name, "relation")?
                }
            }
            ChangeEnum(name, crate::sql::parser::EnumChange::Drop) => {
                self.check_drop_range(name, actor)?;
            }
            WriteRule(_, name, rule) => {
                self.check_relation_owner(actor, &name.name, "table")?;
                if let Some(action) = rule.as_ref().and_then(|r| r.insert()) {
                    self.check_relation_owner(actor, &action.target.name, "table")?;
                }
            }
            AlterDefault(name, ..) => self.check_relation_owner(actor, &name.name, "table")?,
            AlterSequenceOwner(name, owner) => {
                self.check_relation_owner(actor, &name.name, "sequence")?;
                if let Some((table, _)) = owner {
                    self.check_relation_owner(actor, &table.name, "table")?;
                }
            }
            CreateIndex(_, table, ..) | Rewrite(table, _) => {
                self.check_relation_owner(actor, &table.name, "table")?
            }
            CommentIndex(..) | DropIndex(..) => {
                let names = match statement {
                    CommentIndex(index, _) => std::slice::from_ref(index),
                    DropIndex(names, _) => names.as_slice(),
                    _ => unreachable!(),
                };
                for index in names {
                    if let Some((table, _)) = self
                        .tables
                        .iter()
                        .find(|(_, t)| t.index_names().any(|n| n == index.name))
                    {
                        self.check_relation_owner(actor, table, "index")
                            .map_err(|e| {
                                if e.code == "42501" {
                                    SqlError::new(
                                        "42501",
                                        format!("must be owner of index {}", index.name),
                                    )
                                } else {
                                    e
                                }
                            })?
                    }
                }
            }
            Drop(names, ..) => {
                for n in names {
                    self.check_relation_owner(actor, &n.name, "table")?
                }
            }
            DropView(view, _) => self.check_relation_owner(actor, &view.name, "view")?,
            _ => (),
        }
        Ok(())
    }
    pub(in crate::sql::engine) fn own_relation(&mut self, name: &str, owner: u32) -> Result<()> {
        let id = *self
            .relation_oids
            .get(name)
            .ok_or_else(|| SqlError::new("42P01", "missing relation identity"))?;
        self.namespaces.acls.own(id, owner);
        for (sequence, seq_id) in &self.sequence_ids {
            if self
                .sequence_owners
                .get(seq_id)
                .is_some_and(|entry| entry.table == name)
            {
                self.namespaces
                    .acls
                    .own(self.relation_oids[sequence], owner);
            }
        }
        self.class_catalog.take();
        Ok(())
    }
    pub(super) fn reassign(&mut self, actor: u32, old: &str, new: &str) -> Result<()> {
        let source = self.resolve_role(self.namespaces.acls.owner(), old)?;
        let target = self.resolve_role(self.namespaces.acls.owner(), new)?;
        let acl = &mut self.namespaces.acls;
        if !acl.inherits(actor, source) {
            return Err(
                SqlError::new("42501", "permission denied to reassign objects").detail(format!(
                    "Only roles with privileges of role \"{old}\" may reassign objects owned by it."
                )),
            );
        }
        if !acl.can_set(actor, target) {
            return Err(SqlError::new(
                "42501",
                format!("must be able to SET ROLE \"{new}\""),
            ));
        }
        if source == 10 {
            return Err(SqlError::new(
                "0A000",
                "reassigning bootstrap objects is unsupported",
            ));
        }
        if self.databases.values().any(|db| db.owner == source) {
            if !self.can_create_database(actor) {
                return Err(SqlError::new(
                    "42501",
                    "permission denied to change owner of database",
                ));
            }
            for db in self.databases.values_mut().filter(|db| db.owner == source) {
                db.owner = target;
            }
        }
        let transfers = self
            .enum_types()
            .definitions
            .iter()
            .filter_map(|(&id, d)| {
                (d.range.is_some() && self.namespaces.acls.owner_id(id) == source).then_some(id)
            })
            .collect::<Vec<_>>();
        for id in transfers {
            self.namespaces.acls.transfer_usage(id, source, target);
        }
        let acl = &mut self.namespaces.acls;
        for id in acl
            .owners
            .values_mut()
            .chain(acl.schema_owners.values_mut())
        {
            if *id == source {
                *id = target
            }
        }
        acl.owners.retain(|_, id| *id != 10);
        acl.schema_owners.retain(|_, id| *id != 10);
        for op in self.routines.operators.values_mut() {
            if op.owner == source {
                op.owner = target
            }
        }
        self.namespace_catalog.take();
        self.enum_type_catalog.take();
        self.routine_catalog.take();
        Ok(())
    }
}
impl Privileges {
    pub(in crate::sql::engine) fn schema_owner(&self, id: u32) -> u32 {
        self.schema_owners.get(&id).copied().unwrap_or(10)
    }

    pub(in crate::sql::engine) fn own(&mut self, id: u32, owner: u32) {
        if owner == 10 {
            self.owners.remove(&id);
        } else {
            self.owners.insert(id, owner);
        }
    }
    pub(in crate::sql::engine) fn remove_schema(&mut self, id: u32) {
        self.defaults.retain(|(_, schema, _)| *schema != id);
        self.schema_owners.remove(&id);
        self.schema_rights.remove(&id);
    }
    pub(in crate::sql::engine) fn schema_create(
        &self,
        actor: u32,
        schema: &str,
        n: &namespaces::Namespaces,
    ) -> bool {
        self.schema_privilege(actor, schema, n, 2)
    }

    fn schema_privilege(
        &self,
        actor: u32,
        schema: &str,
        n: &namespaces::Namespaces,
        flag: u8,
    ) -> bool {
        let direct = n.oid(schema).and_then(|id| self.schema_rights.get(&id));
        actor == 10
            || n.oid(schema)
                .is_some_and(|id| self.inherits(actor, self.schema_owner(id)))
            || n.public_grant(schema) & flag != 0
            || direct.is_some_and(|r| {
                r.iter()
                    .any(|(&oid, v)| v & flag != 0 && self.inherits(actor, oid))
            })
    }
}
impl Catalog {
    // REGTYPE input may resolve dynamically from a string after parsing.
    pub(in crate::sql::engine) fn type_schema_usage(&self) -> BTreeMap<String, BTreeSet<u32>> {
        let mut result = BTreeMap::new();
        for schema in self
            .enum_types()
            .definitions
            .values()
            .filter_map(|def| def.array_schema())
        {
            result.entry(schema.clone()).or_insert_with(|| {
                let acl = &self.namespaces.acls;
                acl.role_oids()
                    .into_values()
                    .filter(|&role| acl.schema_privilege(role, schema, &self.namespaces, 1))
                    .chain(acl.superusers())
                    .collect()
            });
        }
        result
    }

    // Only the session's parser snapshot carries role-specific lookup restrictions.
    pub(in crate::sql) fn parser_types(
        &self,
        role: Option<u32>,
        columns: bool,
    ) -> Result<crate::sql::enums::Registry> {
        let mut types = self.enum_types().clone();
        if role.is_none_or(|id| id == 10) {
            if columns {
                types.row_columns = self
                    .tables
                    .iter()
                    .map(|(k, t)| {
                        (
                            k.clone(),
                            t.columns.iter().map(|c| (c.name.clone(), c.ty)).collect(),
                        )
                    })
                    .collect();
            }
            types.row_candidates = self
                .tables
                .keys()
                .filter_map(|name| self.relation_oids.get(name).map(|oid| (name.clone(), *oid)))
                .collect();
        }
        if let Some(actor) = role.filter(|_| !types.definitions.is_empty()) {
            if !self.effective_role(role)?.1 {
                for schema in types.definitions.values().filter_map(|d| d.array_schema()) {
                    if !self
                        .namespaces
                        .acls
                        .schema_privilege(actor, schema, &self.namespaces, 1)
                    {
                        types.denied_schemas.insert(schema.clone());
                    }
                }
            }
        }
        Ok(types)
    }
    pub(super) fn change_owner(
        &mut self,
        name: &str,
        new: &str,
        kind: &str,
        actor: u32,
    ) -> Result<()> {
        self.check_relation_owner(actor, name, kind)?;
        let owner = self.resolve_role(self.namespaces.acls.owner(), new)?;
        let acl = &self.namespaces.acls;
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
        self.own_relation(name, owner)
    }
    pub(in crate::sql::engine) fn schema_owner(
        &mut self,
        name: &str,
        new: &str,
        actor: u32,
        create: bool,
    ) -> Result<&'static str> {
        let owner = self.resolve_role(self.namespaces.acls.owner(), new)?;
        let acl = &self.namespaces.acls;
        let current = if create {
            None
        } else {
            Some(self.namespaces.oid(name).ok_or_else(|| {
                SqlError::new("3F000", format!("schema \"{name}\" does not exist"))
            })?)
        };
        if let Some(id) = current {
            if !acl.inherits(actor, acl.schema_owners.get(&id).copied().unwrap_or(10)) {
                return Err(SqlError::new(
                    "42501",
                    format!("must be owner of schema {name}"),
                ));
            }
        }
        if !acl.can_set(actor, owner) {
            return Err(SqlError::new(
                "42501",
                format!("must be able to SET ROLE \"{new}\""),
            ));
        }
        if !acl.database_create(actor) {
            return Err(SqlError::new(
                "42501",
                format!("permission denied for database {}", self.database_name),
            ));
        }
        let id = match current {
            Some(id) => id,
            None => self.namespaces.create(name.into())?,
        };
        if id < 16384 || self.namespaces.scoped.contains_key(name) {
            return Err(SqlError::new(
                "0A000",
                "only user-created empty schemas can be reassigned",
            ));
        }
        if owner == 10 {
            self.namespaces.acls.schema_owners.remove(&id);
        } else {
            self.namespaces.acls.schema_owners.insert(id, owner);
        }
        self.namespace_catalog.take();
        Ok(if create {
            "CREATE SCHEMA"
        } else {
            "ALTER SCHEMA"
        })
    }
}
