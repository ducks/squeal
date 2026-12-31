use super::*;
use crate::sql::{
    SearchPath,
    aggregate_catalog::{self, Definition},
    parser::aggregate::{Ddl, Options},
};

fn conflict(name: &str) -> SqlError {
    SqlError::new(
        "42723",
        format!("function \"{name}\" already exists with same argument types"),
    )
}

impl Catalog {
    pub(super) fn aggregate_oid(&self, schema: &str, name: &str, args: &[Type]) -> Option<u32> {
        self.routines.aggregates.iter().find_map(|(&id, a)| {
            (a.schema == schema && a.name == name && a.args == args).then_some(id)
        })
    }

    fn support_id(&self, name: &RelationName, args: &[Type]) -> Result<u32> {
        if name.catalog_visible() {
            if let Some(oid) =
                crate::sql::type_metadata::signatures().find_map(|(id, n, mut types)| {
                    (n == name.name && types.by_ref().eq(args.iter().map(|t| t.oid() as u32)))
                        .then_some(id)
                })
            {
                return Ok(oid);
            }
            if let Some(oid) = aggregate_catalog::support_oid(&name.name, args) {
                return Ok(oid);
            }
            if let Some((oid, ..)) = builtin_signatures().iter().find(|(id, _, _, types, _)| {
                crate::sql::functions::name_for_oid(*id) == Some(&name.name) && *types == args
            }) {
                return Ok(*oid);
            }
        }
        let schema = self.function_schema(name, SearchPath::Public)?;
        if let Some(id) = self.function_oid(&schema, &name.name, args) {
            return Ok(id);
        }
        let mut candidates = self
            .routines
            .named(&schema, &name.name)
            .filter_map(|(id, d)| {
                let sql = d.sql.as_ref()?;
                if sql.args.len() != args.len() {
                    return None;
                }
                let spec = sql.specialize(args, Some(self.enum_types())).ok()?;
                spec.args
                    .iter()
                    .map(|a| a.1)
                    .eq(args.iter().copied())
                    .then_some(id)
            });
        match (candidates.next(), candidates.next()) {
            (Some(id), None) => Ok(id),
            _ => Err(SqlError::new(
                "0A000",
                format!("aggregate support identity unavailable for {name}"),
            )),
        }
    }

    fn links(&self, o: &Options, args: &[Type]) -> Result<[u32; 8]> {
        let mut ids = [0; 8];
        let state = o.state.ok_or_else(|| limit("missing aggregate state"))?;
        let direct = o.direct.unwrap_or(0);
        let inputs = args
            .get(direct..)
            .ok_or_else(|| limit("invalid aggregate argument count"))?;
        let inputs = if inputs.is_empty() && o.variadic {
            args
        } else {
            inputs
        };
        let trans = |state| {
            std::iter::once(state)
                .chain(inputs.iter().copied())
                .collect::<Vec<_>>()
        };
        ids[0] = self.support_id(
            o.transition
                .as_ref()
                .ok_or_else(|| limit("missing transition"))?,
            &trans(state),
        )?;
        if let Some(f) = &o.final_fn {
            let extra = if o.final_extra { args } else { &args[..direct] };
            let params = std::iter::once(state)
                .chain(extra.iter().copied())
                .collect::<Vec<_>>();
            ids[1] = self.support_id(f, &params)?;
        }
        if let Some(f) = &o.combine {
            ids[2] = self.support_id(f, &[state, state])?;
        }
        if let Some(f) = &o.serialize {
            ids[3] = self.support_id(f, &[state])?;
        }
        if let Some(f) = &o.deserialize {
            ids[4] = self.support_id(f, &[Type::Bytea, state])?;
        }
        if let Some(m) = o.moving {
            if let Some(f) = &o.forward {
                ids[5] = self.support_id(f, &trans(m))?;
            }
            if let Some(f) = &o.inverse {
                ids[6] = self.support_id(f, &trans(m))?;
            }
        }
        Ok(ids)
    }
    pub(super) fn validate_aggregates(&self) -> Result<()> {
        for (&id, a) in &self.routines.aggregates {
            if id < 16384
                || !self.available_user_oid(&id)
                || self.routines.definitions.contains_key(&id)
                || self.routines.operators.contains_key(&id)
                || self.routines.comparisons.contains_key(&id)
                || a.name.is_empty()
                || a.name.len() > 63
                || a.name.contains('\0')
                || a.args.len() > crate::sql::routines::MAX_ARGS
                || self.namespaces.oid(&a.schema) != Some(a.namespace)
                || self.aggregate_oid(&a.schema, &a.name, &a.args) != Some(id)
                || self.function_oid(&a.schema, &a.name, &a.args).is_some()
                || a.options.direct.is_some_and(|n| n > a.args.len())
                || a.options.variadic && a.args.is_empty()
            {
                return Err(limit("invalid aggregate identity"));
            }
            let create = Ddl::Create(
                RelationName::new(Some(a.schema.clone()), a.name.clone()),
                a.args.clone(),
                Box::new(a.options.clone()),
                false,
            );
            if create.validate(self, SearchPath::Public)? != a.result
                || self.links(&a.options, &a.args)? != a.functions
            {
                return Err(limit("invalid stored aggregate support function"));
            }
        }
        Ok(())
    }

    pub(super) fn aggregate_ddl(&mut self, ddl: Ddl, path: SearchPath) -> Result<Output> {
        let (name, args) = match &ddl {
            Ddl::Create(n, a, ..)
            | Ddl::Comment(n, a, _)
            | Ddl::Drop(n, a)
            | Ddl::Rename(n, a, _) => (n, a),
        };
        let schema = self.function_schema(name, path)?;
        let old = self.aggregate_oid(&schema, &name.name, args);
        let mut staged = self.clone();
        let tag = if let Ddl::Create(_, _, options, replace) = &ddl {
            let result = ddl.validate(self, path)?;
            if self.function_oid(&schema, &name.name, args).is_some() || old.is_some() && !*replace
            {
                return Err(conflict(&name.name));
            }
            let functions = self.links(options, args)?;
            let mut def = Definition {
                schema: schema.clone(),
                namespace: self.namespaces.oid(&schema).unwrap(),
                name: name.name.clone(),
                args: args.clone(),
                result,
                options: *options.clone(),
                functions,
                comment: None,
            };
            let id = if let Some(id) = old {
                let prior = &self.routines.aggregates[&id];
                if prior.kind() != def.kind() {
                    let kind = match prior.kind() {
                        b'n' => "an ordinary",
                        b'o' => "an ordered-set",
                        _ => "a hypothetical-set",
                    };
                    return Err(SqlError::new("42809", "cannot change routine kind")
                        .detail(format!("\"{name}\" is {kind} aggregate function.")));
                }
                if def.result != prior.result {
                    return Err(SqlError::new(
                        "42P13",
                        "cannot change return type of existing function",
                    )
                    .hint(format!(
                        "Use DROP AGGREGATE {name}({}) first.",
                        prior.arguments()
                    )));
                }
                def.comment.clone_from(&prior.comment);
                id
            } else {
                staged.reserve_relation_oid()?
            };
            staged.routines.aggregates.insert(id, def);
            "CREATE AGGREGATE"
        } else {
            let id = old.ok_or_else(|| ddl.diagnose(self, path))?;
            match &ddl {
                Ddl::Comment(_, _, comment) => {
                    staged
                        .routines
                        .aggregates
                        .get_mut(&id)
                        .unwrap()
                        .comment
                        .clone_from(comment);
                    "COMMENT"
                }
                Ddl::Rename(_, _, target) => {
                    if self.function_oid(&schema, target, args).is_some()
                        || self.aggregate_oid(&schema, target, args).is_some()
                    {
                        return Err(conflict(target));
                    }
                    staged
                        .routines
                        .aggregates
                        .get_mut(&id)
                        .unwrap()
                        .name
                        .clone_from(target);
                    "ALTER AGGREGATE"
                }
                Ddl::Drop(..) => {
                    staged.routines.aggregates.remove(&id);
                    "DROP AGGREGATE"
                }
                _ => unreachable!(),
            }
        };
        staged.aggregate_table.take();
        staged.routine_catalog.take();
        staged.validate()?;
        *self = staged;
        Ok(Output::command(tag))
    }

    pub(super) fn drop_dependent_aggregates(&mut self, id: u32, dropped: &mut Vec<String>) {
        self.routines.aggregates.retain(|_, a| {
            if a.functions.contains(&id) {
                dropped.push(format!("function {}({})", a.name, a.arguments()));
                false
            } else {
                true
            }
        });
        self.aggregate_table.take();
        self.routine_catalog.take();
    }

    pub(super) fn user_aggregate_table(&self) -> Table {
        let mut rows = aggregate_catalog::rows();
        rows.extend(self.routines.aggregates.iter().map(|(&id, a)| a.row(id)));
        let mut fields = aggregate_catalog::FIELDS.to_vec();
        fields.extend([("tableoid", Type::Oid), ("ctid", crate::sql::tid::TYPE)]);
        for (i, row) in rows.iter_mut().enumerate() {
            row.extend([Value::Integer(2600), Value::Tid(0, (i + 1) as u16)]);
        }
        column_catalogs::relation("pg_aggregate", &fields, rows)
    }
}
