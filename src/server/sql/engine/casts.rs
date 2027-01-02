use super::*;
use crate::sql::base::{self, Cast, Ddl, Definition, Method, MethodSpec};

fn invalid() -> SqlError {
    SqlError::new("42804", "invalid base type or cast definition")
}
fn dependent() -> SqlError {
    SqlError::new("2BP01", "other objects depend on this object")
}

impl Catalog {
    fn base_dependents(&self, id: u32) -> BTreeMap<u32, String> {
        let types = self.enum_types();
        let target = Type::Base(id);
        let mut objects = BTreeMap::new();
        for (&oid, f) in &self.routines.definitions {
            if f.sql
                .as_ref()
                .is_some_and(|sig| sig.result == target || sig.types().contains(&target))
            {
                let args = f
                    .types()
                    .into_iter()
                    .map(|ty| base::name(ty, types))
                    .collect::<Vec<_>>()
                    .join(",");
                objects.insert(
                    oid,
                    format!("function {}({args})", crate::sql::regclass::quote(&f.name)),
                );
            }
        }
        for (&oid, d) in &types.definitions {
            if d.scalar_domain == Some(target) {
                objects.insert(
                    oid,
                    format!("type {}", crate::sql::regclass::quote(&d.name)),
                );
            }
        }
        objects
    }

    pub(super) fn base_dependency(&self, id: u32, function: Option<u32>) -> SqlError {
        let types = self.enum_types();
        let type_label = format!("type {}", base::name(Type::Base(id), types));
        let mut objects = self.base_dependents(id);
        let mut details = Vec::new();
        let mut domain_edges = Vec::new();
        let object = if let Some(oid) = function {
            let Some(name) = objects.remove(&oid) else {
                return dependent();
            };
            details.push(format!("{type_label} depends on {name}"));
            if types
                .base
                .types
                .get(&id)
                .and_then(Option::as_ref)
                .is_some_and(|d| d.output == oid || d.support.send == Some(oid))
            {
                // Domain output and send are direct dependencies on the codec.
                objects.retain(|child, label| {
                    if types.definitions.contains_key(child) {
                        domain_edges.push(format!("{label} depends on {name}"));
                        false
                    } else {
                        true
                    }
                });
            }
            name
        } else {
            type_label.clone()
        };
        details.extend(
            objects
                .into_values()
                .map(|label| format!("{label} depends on {type_label}")),
        );
        details.extend(domain_edges);
        SqlError::new(
            "2BP01",
            format!("cannot drop {object} because other objects depend on it"),
        )
        .detail(details.join("\n"))
        .hint("Use DROP ... CASCADE to drop the dependent objects too.")
    }

    fn cast_function(&self, name: &RelationName, arg: Type) -> Result<u32> {
        name.require_public_write()?;
        self.routines
            .resolve_signature("public", &name.name, &[arg])
            .ok_or_else(|| SqlError::new("42883", format!("function {name} does not exist")))
    }
    fn validate_cast(&self, c: Cast) -> Result<()> {
        let reg = &self.enum_types().base;
        if c.source == c.target
            || !matches!(c.source, Type::Base(_)) && !matches!(c.target, Type::Base(_))
        {
            return Err(invalid());
        }
        let from = reg.layout(c.source)?;
        let to = reg.layout(c.target)?;
        match c.method {
            Method::Binary if from != to => {
                return Err(SqlError::new(
                    "42P17",
                    "source and target data types are not physically compatible",
                ));
            }
            Method::Function(f, extra) => {
                let sig = self
                    .routines
                    .definitions
                    .get(&f)
                    .and_then(|d| d.sql.as_ref())
                    .ok_or_else(invalid)?;
                if sig.types() != [c.source] {
                    return Err(invalid());
                }
                if sig.result == c.target {
                    if extra.is_some() {
                        return Err(invalid());
                    }
                } else if !reg.find(sig.result, c.target).is_some_and(|(id, other)| {
                    extra == Some(id) && other.implicit && other.method == Method::Binary
                }) {
                    return Err(invalid());
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn validate_casts(&self) -> Result<()> {
        let types = self.enum_types();
        let reg = &types.base;
        if reg.types.len() > 128 || reg.casts.len() > 256 {
            return Err(limit("too many base types or casts"));
        }
        for (&id, def) in &reg.types {
            let ty = types.definitions.get(&id).ok_or_else(invalid)?;
            if !ty.labels.is_empty()
                || ty.scalar_domain.is_some()
                || ty.varchar_domain
                || ty.text_domain
                || ty.int_array_domain
                || ty.range.is_some()
            {
                return Err(invalid());
            }
            if let Some(def) = def {
                if def.storage.is_some_and(|s| {
                    def.layout.size() != -1 || !matches!(s, b'p' | b'm' | b'x' | b'e')
                }) {
                    return Err(invalid());
                }
                if def
                    .preference
                    .is_some_and(|p| !p.category.is_ascii_graphic())
                {
                    return Err(invalid());
                }
                if (!def.support.empty() && def.layout != base::Layout::Varchar)
                    || (def.support.varchar_mod_out && !def.support.varchar_mod_in)
                {
                    return Err(invalid());
                }
                for (oid, input) in def.codecs() {
                    let f = self.routines.definitions.get(&oid).ok_or_else(invalid)?;
                    let sig = f.sql.as_ref().ok_or_else(invalid)?;
                    if (!sig.internal && sig.module.is_none())
                        || base::internal(&f.body, sig)? != (id, def.layout, input)
                    {
                        return Err(invalid());
                    }
                }
            }
        }
        for (&oid, &cast) in &reg.casts {
            if u64::from(oid) < relation_identity::FIRST_USER_OID
                || u64::from(oid) >= self.next_relation_oid.unwrap_or(0)
                || self.relation_oids.values().any(|v| *v == oid)
                || self.routines.definitions.contains_key(&oid)
                || types.definitions.iter().any(|(id, d)| {
                    *id == oid
                        || d.array_oid == Some(oid)
                        || d.range_array_oid == Some(oid)
                        || d.label_oids.contains(&oid)
                })
                || reg.find(cast.source, cast.target) != Some((oid, cast))
            {
                return Err(invalid());
            }
            self.validate_cast(cast)?;
        }
        Ok(())
    }
    pub(super) fn cast_ddl(
        &mut self,
        ddl: Ddl,
        context: EvaluationContext,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<Output> {
        let mut staged = self.clone();
        let mut dropped = Vec::new();
        let tag = match ddl {
            Ddl::AlterBase(name, options) => {
                name.require_public_write()?;
                if context.role_oid.is_some_and(|actor| actor != 10) {
                    return Err(SqlError::new(
                        "0A000",
                        "changing type storage under SET ROLE is unsupported",
                    ));
                }
                let id = self.enum_types().resolve(None, &name.name).ok_or_else(|| {
                    SqlError::new("42704", format!(r#"type "{name}" does not exist"#))
                })?;
                let def = staged
                    .enums
                    .as_mut()
                    .and_then(|r| r.base.types.get_mut(&id))
                    .ok_or_else(invalid)?
                    .as_mut()
                    .ok_or_else(|| {
                        SqlError::new("42704", format!(r#"type "{name}" is only a shell"#))
                    })?;
                if let Some(storage) = options.storage {
                    if storage == b'p' && def.storage.is_some_and(|s| s != b'p') {
                        return Err(SqlError::new(
                            "42P17",
                            "cannot change type's storage to PLAIN",
                        ));
                    }
                    if def.layout.size() != -1
                        || self.tables.values().any(|t| {
                            t.columns
                                .iter()
                                .any(|c| c.ty.domain_base() == Type::Base(id))
                        })
                    {
                        return Err(SqlError::new(
                            "0A000",
                            "type storage requires an unused variable-length base type",
                        ));
                    }
                    def.storage = Some(storage);
                }
                let mut support = options.support;
                if let Some(send) = options.send {
                    support.send = Some(self.cast_function(&send, Type::Base(id))?);
                }
                if let Some(receive) = options.receive {
                    receive.require_public_write()?;
                    support.receive = Some(
                        self.routines
                            .resolve_signature(
                                "public",
                                &receive.name,
                                &[Type::Internal, Type::Oid, Type::Int4],
                            )
                            .ok_or_else(|| {
                                SqlError::new("42883", format!("function {receive} does not exist"))
                            })?,
                    );
                }
                if !support.empty() {
                    if def.layout != base::Layout::Varchar {
                        return Err(SqlError::new(
                            "0A000",
                            "unsupported base type support function layout",
                        ));
                    }
                    support.send = support.send.or(def.support.send);
                    support.receive = support.receive.or(def.support.receive);
                    support.varchar_mod_in |= def.support.varchar_mod_in;
                    support.varchar_mod_out |= def.support.varchar_mod_out;
                    support.raw_subscript |= def.support.raw_subscript;
                    support.ts_analyze |= def.support.ts_analyze;
                    if support.varchar_mod_out && !support.varchar_mod_in {
                        return Err(SqlError::new(
                            "42P17",
                            "type modifier output function is useless without a type modifier input function",
                        ));
                    }
                    def.support = support;
                }
                "ALTER TYPE"
            }
            Ddl::CommentType(name, text) => {
                require_writable_with_path(&name, context.search_path, "type")?;
                let id = staged
                    .enum_types()
                    .resolve(None, &name.name)
                    .ok_or_else(|| {
                        SqlError::new("42704", format!(r#"type "{}" does not exist"#, name.name))
                    })?;
                if !staged.enum_types().base.composites.contains_key(&id) {
                    return Err(SqlError::new(
                        "0A000",
                        "type comments require a composite type",
                    ));
                }
                staged.set_comment(id, 0, text)?;
                "COMMENT"
            }
            Ddl::AlterAttribute(name, field, ty) => {
                staged.alter_attribute(name, &field, ty)?;
                "ALTER TYPE"
            }
            Ddl::AddAttribute(name, field, ty) => {
                staged.append_attribute(name, field, ty)?;
                "ALTER TYPE"
            }
            Ddl::Composite(name, fields) => {
                staged.create_composite(name, fields, context.role_oid)?;
                "CREATE TYPE"
            }
            Ddl::Typed(options) => {
                staged.create_typed_table(*options, context, notices)?;
                "CREATE TABLE"
            }
            Ddl::DropType(name, cascade)
                if self
                    .enum_types()
                    .resolve(name.schema.as_deref(), &name.name)
                    .is_some_and(|id| self.enum_types().base.composites.contains_key(&id)) =>
            {
                staged.drop_composite(name, cascade, &mut dropped, context)?;
                "DROP TYPE"
            }
            Ddl::Shell(name) => {
                let key = name.name.clone();
                staged.create_user_type(name, vec![], None)?;
                let oid = staged
                    .enum_types()
                    .resolve(None, &key)
                    .ok_or_else(invalid)?;
                staged
                    .enums
                    .as_mut()
                    .ok_or_else(invalid)?
                    .base
                    .types
                    .insert(oid, None);
                "CREATE TYPE"
            }
            Ddl::Internal(name, mut body, pos, implicit) => {
                name.require_public_write()?;
                let sig = body.sql.as_mut().ok_or_else(invalid)?;
                let mut created = false;
                if let Some(ty) = &implicit {
                    ty.require_public_write()?;
                    if let Some(id) = staged.enum_types().resolve(None, &ty.name) {
                        sig.result = Type::Base(id);
                    } else {
                        created = true;
                        staged.cast_ddl(Ddl::Shell(ty.clone()), context, notices)?;
                        let id = staged
                            .enum_types()
                            .resolve(None, &ty.name)
                            .ok_or_else(invalid)?;
                        sig.result = Type::Base(id);
                        notices.push(
                            SqlError::new("42704", format!(r#"type "{ty}" is not yet defined"#))
                                .detail("Creating a shell type definition."),
                        );
                    }
                }
                let (id, input) = if sig.module.is_some() {
                    match (sig.types().as_slice(), sig.result) {
                        ([Type::Cstring], Type::Base(id)) => (id, base::Internal::Input),
                        ([Type::Base(id)], Type::Cstring) => (*id, base::Internal::Output),
                        _ => return Err(invalid()),
                    }
                } else {
                    let (id, _, op) = base::internal(&body.source, sig)?;
                    (id, op)
                };
                let ty = base::name(Type::Base(id), staged.enum_types());
                if !created
                    && staged
                        .enum_types()
                        .base
                        .types
                        .get(&id)
                        .ok_or_else(invalid)?
                        .is_none()
                {
                    notices.push(
                        if matches!(input, base::Internal::Input | base::Internal::Receive) {
                            SqlError::new("42809", format!("return type {ty} is only a shell"))
                        } else {
                            SqlError::new("42809", format!("argument type {ty} is only a shell"))
                                .at(pos)
                        },
                    );
                }
                staged.create_function(name, body, false, context)?;
                "CREATE FUNCTION"
            }
            Ddl::Incomplete(name, input, has_output) => {
                name.require_public_write()?;
                if self.enum_types().resolve(None, &name.name).is_none() {
                    return Err(SqlError::new("42710",format!(r#"type "{name}" does not exist"#))
                        .hint("Create the type as a shell type, then create its I/O functions, then do a full CREATE TYPE."));
                }
                let Some(input) = input else {
                    return Err(SqlError::new(
                        "42P17",
                        "type input function must be specified",
                    ));
                };
                if !has_output {
                    return Err(SqlError::new(
                        "42P17",
                        "type output function must be specified",
                    ));
                }
                if input
                    .schema
                    .as_deref()
                    .is_none_or(|schema| schema == "pg_catalog")
                    && crate::sql::functions::named(&input.name).is_some_and(|f| {
                        crate::sql::functions::input_functions().any(|(_, i)| i == f)
                    })
                {
                    return Err(SqlError::new(
                        "42P17",
                        format!("type input function {input} must return type {name}"),
                    ));
                }
                return Err(SqlError::new("0A000", "unsupported base type layout"));
            }
            Ddl::Complete(name, input, output, layout, default, preference) => {
                name.require_public_write()?;
                let id = self
                    .enum_types()
                    .resolve(None, &name.name)
                    .ok_or_else(invalid)?;
                let input = if layout == base::Layout::Varchar {
                    input.require_public_write()?;
                    self.routines
                        .resolve_signature(
                            "public",
                            &input.name,
                            &[Type::Cstring, Type::Oid, Type::Int4],
                        )
                        .ok_or_else(invalid)?
                } else {
                    self.cast_function(&input, Type::Cstring)?
                };
                let layout = match layout {
                    base::Layout::Text if self.routines.definitions[&input].body == "boolin" => {
                        base::Layout::VariableBool
                    }
                    other => other,
                };
                let def = Definition {
                    input,
                    output: self.cast_function(&output, Type::Base(id))?,
                    layout,
                    support: Default::default(),
                    storage: (layout == base::Layout::Varchar).then_some(b'm'),
                    preference,
                    default,
                };
                let entry = staged
                    .enums
                    .as_mut()
                    .ok_or_else(invalid)?
                    .base
                    .types
                    .get_mut(&id)
                    .ok_or_else(invalid)?;
                if entry.replace(def).is_some() {
                    return Err(SqlError::new("42710", "type already exists"));
                }
                "CREATE TYPE"
            }
            Ddl::Create(source, target, spec, implicit) => {
                let reg = &self.enum_types().base;
                if reg.find(source, target).is_some() {
                    return Err(SqlError::new("42710", "cast already exists"));
                }
                let method = match spec {
                    MethodSpec::Binary => Method::Binary,
                    MethodSpec::InOut => Method::InOut,
                    MethodSpec::Function(name, arg) => {
                        let f = self.cast_function(&name, arg)?;
                        let ret = self.routines.definitions[&f]
                            .sql
                            .as_ref()
                            .ok_or_else(invalid)?
                            .result;
                        Method::Function(f, reg.find(ret, target).map(|(id, _)| id))
                    }
                };
                let cast = Cast {
                    source,
                    target,
                    method,
                    implicit,
                };
                self.validate_cast(cast)?;
                let id = staged.reserve_relation_oid()?;
                staged
                    .enums
                    .as_mut()
                    .ok_or_else(invalid)?
                    .base
                    .casts
                    .insert(id, cast);
                "CREATE CAST"
            }
            Ddl::Drop(source, target) => {
                let (id, _) = self.enum_types().base.find(source, target).ok_or_else(|| {
                    SqlError::new(
                        "42704",
                        format!(
                            "cast from type {} to type {} does not exist",
                            source.display_name(),
                            target.display_name()
                        ),
                    )
                })?;
                staged
                    .enums
                    .as_mut()
                    .ok_or_else(invalid)?
                    .base
                    .casts
                    .remove(&id);
                "DROP CAST"
            }
            Ddl::DropFunction(name, args) => {
                let types = args.as_deref().ok_or_else(invalid)?;
                let schema = self.function_schema(&name, context.search_path)?;
                let id = self
                    .function_oid(&schema, &name.name, types)
                    .ok_or_else(|| {
                        SqlError::new("42883", format!("function {name} does not exist"))
                    })?;
                staged.drop_dependent_aggregates(id, &mut dropped);
                if let Some(types) = staged.enums.as_mut() {
                    types.base.casts.retain(|_, cast| {
                        if matches!(cast.method,Method::Function(f,_) if f==id) {
                            dropped.push(cast.label(self.enum_types()));
                            false
                        } else {
                            true
                        }
                    });
                }
                staged.drop_routine(
                    name,
                    args.as_deref(),
                    context.search_path,
                    crate::sql::parser::RoutineKind::Function,
                )?;
                "DROP FUNCTION"
            }
            Ddl::DropType(name, cascade) => {
                name.require_public_write()?;
                let unsupported = || SqlError::new("0A000", "DROP TYPE supports base types only");
                let id = self
                    .enum_types()
                    .resolve(None, &name.name)
                    .ok_or_else(unsupported)?;
                if staged.has_default_hash_class(Type::Base(id))
                    || staged
                        .enum_types()
                        .base
                        .composites
                        .values()
                        .flatten()
                        .any(|(_, ty)| *ty == Type::Base(id))
                {
                    return Err(dependent());
                }
                if staged.tables.values().any(|table| {
                    table
                        .columns
                        .iter()
                        .any(|c| c.ty.domain_base() == Type::Base(id))
                }) {
                    if !cascade {
                        return Err(dependent());
                    }
                    return Err(SqlError::new(
                        "0A000",
                        "dropping dependent base type columns is unsupported",
                    ));
                }
                let types = staged.enums.as_mut().ok_or_else(unsupported)?;
                types.base.types.remove(&id).ok_or_else(unsupported)?;
                types.definitions.remove(&id);
                for (oid, label) in self.base_dependents(id) {
                    if !cascade {
                        return Err(self.base_dependency(id, None));
                    }
                    if let Some(f) = staged.routines.definitions.remove(&oid) {
                        if !f.sql.as_ref().is_some_and(|sig| sig.internal) {
                            return Err(dependent());
                        }
                    } else {
                        types.definitions.remove(&oid).ok_or_else(dependent)?;
                        staged.namespaces.acls.remove_rights(oid);
                    }
                    dropped.push(label);
                }
                types.base.casts.retain(|_, cast| {
                    if cast.source == Type::Base(id) || cast.target == Type::Base(id) {
                        dropped.push(cast.label(self.enum_types()));
                        false
                    } else {
                        true
                    }
                });
                if !cascade && !dropped.is_empty() {
                    return Err(dependent());
                }
                "DROP TYPE"
            }
        };
        staged.column_catalogs = Default::default();
        staged.class_catalog.take();
        staged.enum_type_catalog.take();
        staged.routine_catalog.take();
        staged.routines.invalidate();
        staged.validate().map_err(|e| {
            if tag.starts_with("DROP") {
                dependent()
            } else {
                e
            }
        })?;
        if !dropped.is_empty() {
            let detail = dropped
                .iter()
                .map(|d| format!("drop cascades to {d}"))
                .collect::<Vec<_>>()
                .join("\n");
            notices.push(if dropped.len() == 1 {
                SqlError::new("00000", detail)
            } else {
                SqlError::new(
                    "00000",
                    format!("drop cascades to {} other objects", dropped.len()),
                )
                .detail(detail)
            });
        }
        *self = staged;
        Ok(Output::command(tag))
    }
}
// Derive these edges on demand from the statement snapshot. Index
// replacements and partition attachments change the object addresses.
fn relation_dependencies(catalog: &Catalog, rows: &mut Vec<Vec<Value>>) {
    let mut edge = |obj: u32, sub: usize, class: u32, target: u32, column: usize, kind: u8| {
        rows.push(vec![
            Value::Integer(1259),
            Value::Integer(obj.into()),
            Value::Integer(sub as i64),
            Value::Integer(class.into()),
            Value::Integer(target.into()),
            Value::Integer(column as i64),
            Value::Byte(kind),
        ]);
    };
    let ids = &catalog.relation_oids;
    for (name, t) in &catalog.tables {
        let Some(&id) = ids.get(name) else { continue };
        let schema = scoped::unpack(name).map_or(2200, |(oid, _)| oid);
        edge(id, 0, 2615, schema, 0, b'n');
        if let Some(method) = t.options.as_ref().and_then(|o| o.method)
            && method != 2
        {
            edge(id, 0, 2601, method, 0, b'n');
        }
        if let Some((parent, ..)) = catalog.partitions.children.get(name)
            && let Some(&target) = ids.get(parent)
        {
            edge(id, 0, 1259, target, 0, b'a');
        }
        if let Some(keys) = catalog.range_keys.get(name) {
            let mut seen = BTreeSet::new();
            for key in keys {
                if let Some(pos) = t.columns.iter().position(|c| c.name == *key)
                    && seen.insert(pos)
                {
                    edge(id, t.physical_slot(pos) + 1, 1259, id, 0, b'i');
                }
            }
        }
        if let Some(pk) = &t.primary_key
            && let Some(&index) = ids.get(&pk.name)
            && let Some(c) = t.constraint_oids.get(&pk.name)
        {
            edge(index, 0, 2606, c.oid, 0, b'i');
        }
        let dependencies = |expr: &str, slots: &mut BTreeSet<usize>| {
            if let Ok(expr) = crate::sql::parser::stored_expression(expr)
                && let Ok(bound) = bind::bind(&expr, &t.columns)
            {
                view_projection::columns_outside(&bound, &[], slots);
            }
        };
        for idx in &t.unique_indexes {
            let Some(&index) = ids.get(&idx.name) else {
                continue;
            };
            if idx.constraint.is_some() {
                if let Some(c) = t.constraint_oids.get(&idx.name) {
                    edge(index, 0, 2606, c.oid, 0, b'i')
                }
                continue;
            }
            if idx.attributes().iter().all(|&n| n == 0) {
                edge(index, 0, 1259, id, 0, b'a')
            }
            let mut columns: BTreeSet<_> = idx
                .columns
                .iter()
                .enumerate()
                .filter_map(|(pos, &col)| idx.constant_at(pos).is_none().then_some(col))
                .chain(idx.include.iter().copied())
                .collect();
            if let Some(keys) = &idx.concat_keys {
                columns.extend(keys.iter().map(|&(_, col, _)| col))
            }
            if let Some(expr) = &idx.predicate {
                dependencies(expr, &mut columns)
            }
            for col in columns {
                edge(index, 0, 1259, id, t.physical_slot(col) + 1, b'a')
            }
        }
        for idx in &t.ordered_indexes {
            let Some(&index) = ids.get(idx.name.as_ref()) else {
                continue;
            };
            let (_, attributes) = idx.attributes(t.columns.len());
            if attributes.iter().all(|&n| n == 0) {
                edge(index, 0, 1259, id, 0, b'a')
            }
            let mut columns: BTreeSet<_> = attributes
                .into_iter()
                .filter_map(|n| n.checked_sub(1))
                .collect();
            if let Some(expr) = &idx.predicate {
                dependencies(expr, &mut columns)
            }
            for expr in idx.expressions.iter().flatten() {
                dependencies(expr, &mut columns)
            }
            for col in columns {
                edge(index, 0, 1259, id, t.physical_slot(col) + 1, b'a')
            }
            if let Some(parent) = catalog.partitions.indexes.get(idx.name.as_ref())
                && let Some(&target) = ids.get(parent)
            {
                edge(index, 0, 1259, target, 0, b'P');
                edge(index, 0, 1259, id, 0, b'S');
            }
        }
    }
}

pub(super) fn table(catalog: &Catalog, name: &str) -> Table {
    let mut rows = Vec::new();
    let oid = |v: u32| Value::Integer(v.into());
    if name == "pg_cast" {
        rows.extend(base::BINARY_CASTS.iter().map(|&(id, from, to, context)| {
            vec![
                oid(id),
                oid(from),
                oid(to),
                oid(0),
                Value::Byte(context),
                Value::Byte(b'b'),
            ]
        }));
    }
    for (&id, c) in &catalog.enum_types().base.casts {
        if name == "pg_cast" {
            let (f, method) = match c.method {
                Method::Binary => (0, b'b'),
                Method::InOut => (0, b'i'),
                Method::Function(f, _) => (f, b'f'),
            };
            rows.push(vec![
                oid(id),
                oid(c.source.oid() as u32),
                oid(c.target.oid() as u32),
                oid(f),
                Value::Byte(if c.implicit { b'i' } else { b'e' }),
                Value::Byte(method),
            ]);
        } else {
            for (class, obj) in c.dependencies() {
                rows.push(vec![
                    oid(2605),
                    oid(id),
                    oid(0),
                    oid(class),
                    oid(obj),
                    oid(0),
                    Value::Byte(b'n'),
                ]);
            }
        }
    }
    if name == "pg_depend" {
        relation_dependencies(catalog, &mut rows);
        for (name, table) in &catalog.tables {
            let Some(&id) = catalog.relation_oids.get(name) else {
                continue;
            };
            for (i, column) in table.columns.iter().enumerate() {
                if let Type::Base(ty) = column.ty {
                    rows.push(vec![
                        oid(1259),
                        oid(id),
                        oid(i as u32 + 1),
                        oid(1247),
                        oid(ty),
                        oid(0),
                        Value::Byte(b'n'),
                    ]);
                }
            }
        }
        for (&id, o) in &catalog.routines.operators {
            for (class, obj) in std::iter::once((2615, 2200)).chain(
                [o.code, o.planner[0], o.planner[1]]
                    .into_iter()
                    .filter(|id| *id >= 16384)
                    .map(|id| (1255, id)),
            ) {
                rows.push(vec![
                    oid(2617),
                    oid(id),
                    oid(0),
                    oid(class),
                    oid(obj),
                    oid(0),
                    Value::Byte(b'n'),
                ])
            }
        }
    }
    use Type::{Char, Int4, Oid};
    let fields: &[(&str, Type)] = if name == "pg_cast" {
        &[
            ("oid", Oid),
            ("castsource", Oid),
            ("casttarget", Oid),
            ("castfunc", Oid),
            ("castcontext", Char),
            ("castmethod", Char),
        ]
    } else {
        &[
            ("classid", Oid),
            ("objid", Oid),
            ("objsubid", Int4),
            ("refclassid", Oid),
            ("refobjid", Oid),
            ("refobjsubid", Int4),
            ("deptype", Char),
        ]
    };
    column_catalogs::relation(name, fields, rows)
}
