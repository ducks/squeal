use super::*;
use crate::sql::parser::typed::Typed;
use crate::sql::regclass::quote;

impl Catalog {
    pub(in crate::sql) fn matches_composite(&self, name: &str, id: u32) -> bool {
        self.tables
            .get(name)
            .zip(self.enum_types().base.composites.get(&id))
            .is_some_and(|(t, fields)| {
                t.columns
                    .iter()
                    .map(|c| (&c.name, c.ty))
                    .eq(fields.iter().map(|(n, ty)| (n, *ty)))
            })
    }

    // Called on a staged catalog. A composite owns three distinct identities.
    pub(super) fn create_composite(
        &mut self,
        name: RelationName,
        fields: Vec<(String, Type)>,
        actor: Option<u32>,
    ) -> Result<()> {
        for (_, ty) in &fields {
            self.enum_types().base.check_column(*ty)?;
        }
        let schema = name.schema.filter(|s| s != "public");
        let key = self.schema_relation(schema.as_deref().unwrap_or("public"), &name.name)?;
        if self.relation_oids.contains_key(&key) {
            return Err(SqlError::new(
                "42710",
                format!(r#"type "{}" already exists"#, name.name),
            ));
        }
        let oid = self.reserve_relation_oid()?;
        self.reserve_relation_oid()?;
        let relation = self.reserve_relation_oid()?;
        let mut registry = self.enum_types().clone();
        registry.insert_type(oid, name.name, Vec::new(), None, schema)?;
        let def = registry.definitions.get_mut(&oid).expect("new composite");
        def.assign_ids(oid)?;
        def.relation = Some(relation);
        registry.base.composites.insert(oid, fields);
        registry.validate()?;
        if self.metadata_bytes().saturating_add(registry.bytes() * 2) > MAX_BYTES {
            return Err(limit("composite catalog exceeds memory budget"));
        }
        self.enums = Some(registry);
        if let Some(owner) = actor {
            self.namespaces.acls.own(oid, owner);
        }
        Ok(())
    }

    fn mutable_composite(&mut self, name: &RelationName, ty: Type, append: bool) -> Result<u32> {
        let registry = self
            .enums
            .as_mut()
            .ok_or_else(|| SqlError::new("42704", format!("type \"{name}\" does not exist")))?;
        let id = registry
            .resolve(name.schema.as_deref(), &name.name)
            .ok_or_else(|| SqlError::new("42704", format!("type \"{name}\" does not exist")))?;
        if !crate::sql::record::composite_field(ty) {
            return Err(SqlError::new("0A000", "unsupported composite field type"));
        }
        if registry.base.tables.values().any(|t| *t == id) {
            return Err(SqlError::new(
                "2BP01",
                format!("cannot alter type \"{name}\" because it is the type of a typed table"),
            )
            .hint("Use ALTER ... CASCADE to alter the typed tables too."));
        }
        if let Some(dependent) = registry
            .definitions
            .values()
            .find(|d| d.scalar_domain == Some(Type::Composite(id)) && d.row_default.is_some())
        {
            return Err(SqlError::new(
                "0A000",
                format!(
                    r#"cannot alter type "{name}" because type {} uses it"#,
                    dependent.name
                ),
            ));
        }
        if registry.definitions.values().any(|definition| {
            (definition.scalar_domain == Some(Type::Composite(id)) && (append || !definition.container_checks.is_empty()))
                || matches!(definition.range, Some(crate::sql::ranges::Definition::Int4Composite(parent, _)) if parent == id)
        }) {
            return Err(SqlError::new("0A000", "cannot extend composite with dependent types"));
        }
        if !registry.base.composites.contains_key(&id) {
            return Err(SqlError::new(
                "42809",
                format!("\"{name}\" is not a composite type"),
            ));
        }
        Ok(id)
    }

    pub(super) fn alter_attribute(
        &mut self,
        name: RelationName,
        field: &str,
        ty: Type,
    ) -> Result<()> {
        let id = self.mutable_composite(&name, ty, false)?;
        let base = &mut self.enums.as_mut().unwrap().base;
        let fields = base.composites.get_mut(&id).unwrap();
        let pos = fields
            .iter()
            .position(|(key, _)| key == field)
            .ok_or_else(|| {
                SqlError::new(
                    "42703",
                    format!(
                        "column \"{field}\" of relation \"{}\" does not exist",
                        name.name
                    ),
                )
            })?;
        for (table_name, table) in &self.tables {
            for col in &table.columns {
                if col.ty.domain_base() == Type::Composite(id)
                    || matches!(col.ty, Type::Array(crate::sql::array::Element::Domain(crate::sql::domains::Domain::UserComposite(_,base))) if base == id)
                    || matches!(col.ty, Type::Array(crate::sql::array::Element::Composite(oid, _)) if oid == id)
                {
                    return Err(SqlError::new(
                        "0A000",
                        format!(
                            "cannot alter type \"{}\" because column \"{table_name}.{}\" uses it",
                            name.name, col.name
                        ),
                    ));
                }
            }
        }
        fields[pos].1 = ty;
        // Changing a field to its current type also invalidates prior tuples.
        let stamps = base.attribute_changes.entry(id).or_default();
        stamps.resize(fields.len(), 0);
        stamps[pos] = stamps
            .iter()
            .max()
            .unwrap()
            .checked_add(1)
            .ok_or_else(|| limit("composite generation overflow"))?;
        Ok(())
    }

    // cast_ddl validates the staged registry and rewritten rows before publication.
    pub(super) fn append_attribute(
        &mut self,
        name: RelationName,
        field: String,
        ty: Type,
    ) -> Result<()> {
        let id = self.mutable_composite(&name, ty, true)?;
        let fields = self
            .enums
            .as_mut()
            .unwrap()
            .base
            .composites
            .get_mut(&id)
            .unwrap();
        if fields.iter().any(|(key, _)| key == &field) {
            return Err(SqlError::new(
                "42701",
                format!(
                    "column \"{field}\" of relation \"{}\" already exists",
                    name.name
                ),
            ));
        }
        crate::sql::record::check_width(fields.len() + 1)?;
        fields.push((field, ty));
        for table in self.tables.values_mut() {
            let mut slots = Vec::new();
            for (pos, col) in table.columns.iter().enumerate() {
                if matches!(col.ty, Type::Array(crate::sql::array::Element::Composite(oid, _)) if oid == id)
                {
                    return Err(SqlError::new(
                        "0A000",
                        "cannot extend composite in stored arrays",
                    ));
                }
                if col.ty == Type::Composite(id) {
                    if table.defaults.contains_key(&pos) {
                        return Err(SqlError::new(
                            "0A000",
                            "cannot extend composite in stored defaults",
                        ));
                    }
                    slots.push(pos);
                }
            }
            if slots.is_empty() {
                continue;
            }
            let mut rows = table.rows.to_vec();
            for row in &mut rows {
                for &pos in &slots {
                    if row[pos] == Value::Null {
                        continue;
                    }
                    let Value::Record(old) = std::mem::replace(&mut row[pos], Value::Null) else {
                        return Err(limit("invalid stored composite"));
                    };
                    let mut fields = old.into_fields();
                    fields.push((ty, Value::Null));
                    row[pos] = crate::sql::record::build(
                        fields.into_iter().map(Ok),
                        EvaluationContext::default(),
                    )?;
                }
            }
            table.rows = rows.into();
            table.rebuild_indexes()?;
        }
        Ok(())
    }

    pub(super) fn bind_row_types(
        &mut self,
        sig: &mut crate::sql::routines::Signature,
    ) -> Result<()> {
        for arg in sig
            .args
            .iter_mut()
            .map(|arg| &mut arg.1)
            .chain(sig.outputs.iter_mut().map(|out| &mut out.ty))
            .chain(std::iter::once(&mut sig.result))
        {
            self.bind_row_type(arg)?;
        }
        Ok(())
    }
    pub(super) fn bind_row_type(&mut self, arg: &mut Type) -> Result<()> {
        let Type::Composite(id) = arg else {
            return Ok(());
        };
        if self.enum_types().base.composites.contains_key(id) {
            return Ok(());
        }
        let unsupported = || SqlError::new("0A000", "unsupported table row type");
        let name = self
            .relation_oids
            .iter()
            .find_map(|(key, oid)| (oid == id).then(|| key.clone()))
            .ok_or_else(unsupported)?;
        if let Some((_, ty)) = self.enum_types().base.row_types.get(&name) {
            *id = *ty;
            return Ok(());
        }
        *id = self.register_row_type(name, *id)?;
        Ok(())
    }

    pub(super) fn register_row_type(&mut self, name: String, relation: u32) -> Result<u32> {
        let unsupported = || SqlError::new("0A000", "unsupported table row type");
        let table = self.tables.get(&name).ok_or_else(unsupported)?;
        if scoped::unpack(&name).is_some()
            || self.temporary.is_some()
            || self.materialized(&name)
            || self.partitioned(&name) && !self.partitions.row_keys.contains_key(&name)
            || table.columns.is_empty()
            || table
                .columns
                .iter()
                .any(|c| !crate::sql::record::composite_field(c.ty))
        {
            return Err(unsupported());
        }
        let descriptor = table
            .columns
            .iter()
            .map(|c| (c.name.clone(), c.ty))
            .collect();
        let oid = self.reserve_relation_oid()?;
        let base = &mut self
            .enums
            .get_or_insert_with(|| crate::sql::enums::empty_registry().clone())
            .base;
        base.row_types.insert(name, (relation, oid));
        base.composites.insert(oid, descriptor);

        self.class_catalog.take();
        self.enum_type_catalog.take();
        Ok(oid)
    }

    pub(super) fn validate_typed_tables(&self) -> Result<()> {
        let registry = self.enum_types();
        let mut rows = BTreeSet::new();
        for (name, (relation, id)) in &registry.base.row_types {
            if !rows.insert(*id)
                || *id < 16384
                || u64::from(*id) >= self.next_relation_oid.unwrap_or(0)
                || self.relation_oids.get(name) != Some(relation)
                || self.relation_oids.values().any(|r| r == id)
                || registry.definitions.contains_key(id)
                || self
                    .tables
                    .get(name)
                    .zip(registry.base.composites.get(id))
                    .is_none_or(|(table, fields)| {
                        table
                            .columns
                            .iter()
                            .map(|c| (&c.name, c.ty))
                            .ne(fields.iter().map(|(n, ty)| (n, *ty)))
                    })
            {
                return Err(limit("invalid table row type"));
            }
        }
        for (id, changes) in &registry.base.attribute_changes {
            if !registry.definitions.contains_key(id)
                || changes.is_empty()
                || registry
                    .base
                    .composites
                    .get(id)
                    .is_none_or(|fields| changes.len() > fields.len())
            {
                return Err(limit("invalid composite attribute generations"));
            }
        }
        for (oid, fields) in &registry.base.composites {
            if !registry.definitions.contains_key(oid) && !rows.contains(oid)
                || fields.len() > 128
                || (fields.is_empty() && rows.contains(oid))
                || fields
                    .iter()
                    .map(|(name, _)| name)
                    .collect::<BTreeSet<_>>()
                    .len()
                    != fields.len()
                || fields.iter().any(|(name, ty)| {
                    name.is_empty()
                        || name.len() > 63
                        || match ty {
                            Type::Base(_) => registry.base.check_column(*ty).is_err(),
                            _ => !crate::sql::record::composite_field(*ty),
                        }
                })
            {
                return Err(limit("invalid composite definition"));
            }
        }
        for (name, id) in &registry.base.tables {
            let table = self
                .tables
                .get(name)
                .ok_or_else(|| limit("missing typed table"))?;
            let fields = registry
                .base
                .composites
                .get(id)
                .ok_or_else(|| limit("missing composite type"))?;
            if !table.parents.is_empty()
                || table
                    .columns
                    .iter()
                    .map(|c| (&c.name, c.ty))
                    .ne(fields.iter().map(|(n, t)| (n, *t)))
            {
                return Err(limit("typed table descriptor mismatch"));
            }
        }
        Ok(())
    }
    pub(super) fn create_typed_table(
        &mut self,
        options: Typed,
        context: EvaluationContext,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<()> {
        let Typed {
            name,
            ty,
            position,
            fields,
            if_not_exists,
            primary,
            unique,
        } = options;
        name.require_public_write()?;
        ty.require_public_write()?;
        let reg = self.enum_types();
        if self.tables.contains_key(&ty.name) {
            return Err(SqlError::new(
                "42809",
                format!("type {ty} is the row type of another table"),
            )
            .detail(
                "A typed table must use a stand-alone composite type created with CREATE TYPE.",
            ));
        }
        let wrong = || SqlError::new("42809", format!("type {ty} is not a composite type"));
        let oid = reg.resolve(None, &ty.name).ok_or_else(|| {
            if Type::named(&ty.name).is_ok() {
                return wrong();
            }
            SqlError::new("42704", format!("type \"{ty}\" does not exist")).at(position)
        })?;
        let descriptor = reg.base.composites.get(&oid).ok_or_else(wrong)?;
        if if_not_exists && self.relation_oids.contains_key(&name.name) {
            notices.push(SqlError::new(
                "42P07",
                format!("relation \"{}\" already exists, skipping", name.name),
            ));
            return Ok(());
        }
        let mut columns = descriptor
            .iter()
            .map(|(field, ty)| (field.clone(), *ty, None, None))
            .collect::<Vec<_>>();
        let mut seen = BTreeSet::new();
        for (key, required, default) in fields {
            let column = columns.iter_mut().find(|c| c.0 == key).ok_or_else(|| {
                SqlError::new("42703", format!("column \"{key}\" does not exist"))
            })?;
            if !seen.insert(key.clone()) {
                return Err(SqlError::new(
                    "42701",
                    format!("column \"{key}\" specified more than once"),
                ));
            }
            column.2 = required.then_some(None);
            column.3 = default;
        }
        let mut options = crate::sql::parser::CreateOptions::default();
        for (key, primary) in primary
            .into_iter()
            .map(|k| (k, true))
            .chain(unique.into_iter().map(|k| (k, false)))
        {
            options.keys.push(crate::sql::parser::TableKey {
                deferrable: false,
                name: None,
                primary,
                exclusion: false,
                columns: vec![key],
                include: vec![],
                using_index: None,
                drop_constraint: None,
                position: None,
            });
        }
        execute_with_notices(
            Statement::Create(name.clone(), columns, vec![], Box::new(options)),
            self,
            context,
            notices,
        )?;
        self.enums
            .as_mut()
            .unwrap()
            .base
            .tables
            .insert(name.name, oid);
        self.class_catalog.take();
        Ok(())
    }
    pub(super) fn drop_composite(
        &mut self,
        name: RelationName,
        cascade: bool,
        dropped: &mut Vec<String>,
        context: EvaluationContext,
    ) -> Result<()> {
        let id = self
            .enum_types()
            .resolve(name.schema.as_deref(), &name.name)
            .ok_or_else(|| limit("missing type"))?;
        let mut dependencies = BTreeMap::new();
        let mut tables = Vec::new();
        for (table, &ty) in &self.enum_types().base.tables {
            if ty == id {
                dependencies.insert(self.relation_oids[table], format!("table {}", quote(table)));
                tables.push(RelationName::new(None, table.clone()));
            }
        }
        let mut dependent_types = Vec::new();
        for (&oid, definition) in &self.enum_types().definitions {
            if definition.scalar_domain == Some(Type::Composite(id))
                || matches!(definition.range, Some(crate::sql::ranges::Definition::Int4Composite(parent, _)) if parent == id)
            {
                dependencies.insert(oid, format!("type {}", quote(&definition.name)));
                dependent_types.push(oid);
            }
        }
        let mut functions = Vec::new();
        for (&oid, f) in &self.routines.definitions {
            if let Some(sig) = &f.sql {
                let references = |ty| matches!(ty, Type::Composite(oid)|Type::Array(crate::sql::array::Element::Composite(oid,_)) if oid==id);
                if references(sig.result)
                    || sig.types().into_iter().any(references)
                    || sig.outputs.iter().any(|out| references(out.ty))
                {
                    let args = sig
                        .types()
                        .iter()
                        .map(|t| crate::sql::base::name(*t, self.enum_types()))
                        .collect::<Vec<_>>()
                        .join(",");
                    dependencies.insert(oid, format!("function {}({args})", quote(&f.name)));
                    functions.push(oid);
                }
            }
        }
        if !cascade && !dependencies.is_empty() {
            let detail = dependencies
                .values()
                .map(|d| format!("{d} depends on type {name}"))
                .collect::<Vec<_>>()
                .join("\n");
            return Err(SqlError::new(
                "2BP01",
                format!("cannot drop type {name} because other objects depend on it"),
            )
            .detail(detail)
            .hint("Use DROP ... CASCADE to drop the dependent objects too."));
        }
        dropped.extend(dependencies.into_values());
        for id in functions {
            self.routines.definitions.remove(&id);
        }
        if !tables.is_empty() {
            drop_tables::execute(self, &tables, context.search_path)?;
        }
        let e = self.enums.as_mut().unwrap();
        for oid in dependent_types {
            self.namespaces.acls.remove_rights(oid);
            e.definitions.remove(&oid);
        }
        self.range_catalog.take();
        self.namespaces.acls.remove_rights(id);
        self.relation_comments.remove(&id);
        if let Some(rel) = e.definitions[&id].relation {
            self.relation_comments.remove(&rel);
        }
        self.description_catalog.take();
        e.base.composites.remove(&id);
        e.base.attribute_changes.remove(&id);
        e.definitions.remove(&id);
        Ok(())
    }
}
