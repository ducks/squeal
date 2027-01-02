use super::super::{inference, parameters, regclass};
use super::*;

#[derive(Clone)]
pub(crate) struct Mutation {
    target: RelationName,
    oid: Option<u32>,
    schema: Vec<Column>,
    assignments: Option<Vec<(usize, Bound)>>,
    filter: Option<Bound>,
    returning: Vec<Bound>,
    target_len: usize,
    tid: bool,
    current: Option<super::super::parser::CurrentOf>,
    from: Option<Box<Source>>,
    pub(in super::super) parameter_types: Vec<Type>,
    regclass_targets: Vec<u32>,
    queries: WriteQueries,
}

fn from_plan<'a>(
    source: &Source,
    target: &str,
    catalog: &'a Catalog,
    binding: BindingContext,
) -> Result<SourcePlan<'a>> {
    let mut binding = binding.with_enums(catalog.enum_types());
    binding.routines = Some(catalog.routine_registry());
    bind_source(
        source.clone(),
        catalog,
        &mut BTreeSet::from([target.to_owned()]),
        &mut BTreeMap::new(),
        &mut BTreeSet::new(),
        0,
        binding,
    )
}

// Store syntax and result types, never a plan borrowing the preparation catalog.
#[derive(Clone)]
pub(super) struct WriteQueries {
    binding: BindingContext<'static>,
    queries: Vec<Select>,
    pub(super) types: Vec<Vec<Type>>,
}

impl WriteQueries {
    pub(super) fn bind(
        mut queries: Vec<Select>,
        catalog: &Catalog,
        initial: Option<&[Type]>,
        inference: Option<&std::sync::Arc<inference::Context>>,
        binding: BindingContext,
        regclass_targets: &mut Vec<u32>,
        conflict: bool,
    ) -> Result<Self> {
        let mut types = Vec::with_capacity(queries.len());
        for query in &mut queries {
            if (query.exists_keys.is_some() && !conflict) || query.array_probe {
                return Err(SqlError::new(
                    "0A000",
                    "EXISTS and correlated ARRAY subqueries in mutations are not supported",
                ));
            }
            regclass_targets.extend(regclass::resolve_select(
                query,
                &catalog.relation_names(),
                binding.search_path,
            )?);
            let mut syntax = query.clone();
            if let Some(ctx) = inference {
                inference::attach_select(&mut syntax, ctx)?;
            } else {
                parameters::resolve(&mut syntax, &[])?;
            }
            let plan =
                prepare_select_bound(syntax, catalog, initial.unwrap_or_default(), None, binding)?;
            if let Some(count) = query.exists_keys {
                if count != 1
                    || !matches!(
                        query.sources.as_slice(),
                        [crate::sql::parser::Source::Table(..)]
                    )
                    || query.distinct
                    || !query.order.is_empty()
                    || !query.memberships.is_empty()
                    || !plan.aggregates.is_empty()
                    || plan.window.is_some()
                    || plan.projections.is_empty()
                    || !matches!(plan.projections.last().unwrap().kind, Kind::Column(_))
                    || plan.filter.as_ref().is_some_and(bind::volatile)
                {
                    return Err(SqlError::new(
                        "0A000",
                        "conflict EXISTS requires a simple equality probe",
                    ));
                }
                // Bind the complete SELECT for errors. Only the correlation
                // column is evaluated when the mutation reads membership.
                let Some(crate::sql::parser::Item::Expr(key, _)) = query.items.pop() else {
                    return Err(SqlError::new("0A000", "missing conflict correlation key"));
                };
                query.items = vec![crate::sql::parser::Item::Expr(key, None)];
                query.exists_keys = None;
                types.push(vec![plan.projections.last().unwrap().ty]);
                continue;
            }
            // The outer expression validates width and reports its own position.
            types.push(plan.projections.iter().map(|p| p.ty).collect());
        }
        Ok(Self {
            queries,
            types,
            binding: binding.without_enums(),
        })
    }

    pub(super) fn plans<'a>(
        &self,
        catalog: &'a Catalog,
        parameter_types: &[Type],
    ) -> Result<Vec<PreparedSelect<'a>>> {
        let mut plans = Vec::new();
        for (query, types) in self.queries.iter().zip(&self.types) {
            let mut syntax = query.clone();
            parameters::resolve(&mut syntax, parameter_types)?;
            let plan = prepare_select_bound(syntax, catalog, parameter_types, None, self.binding)?;
            if plan.projections.len() != 1 || types.as_slice() != [plan.projections[0].ty] {
                return Err(SqlError::new(
                    "0A000",
                    "prepared subquery result type changed",
                ));
            }
            plans.push(plan);
        }
        Ok(plans)
    }
}

impl Mutation {
    pub(super) fn conflict_subplan(
        &self,
        catalog: &Catalog,
        alias: &str,
        context: EvaluationContext,
    ) -> Result<Option<Vec<String>>> {
        let Some(Bound {
            kind: Kind::Exists(0, probes),
            ..
        }) = &self.filter
        else {
            return Ok(None);
        };
        let [
            Bound {
                kind: Kind::Column(outer),
                ..
            },
        ] = probes.as_slice()
        else {
            return Err(explain::unsupported());
        };
        let query = &self.queries.queries[0];
        let [Source::Table(relation, inner_alias)] = query.sources.as_slice() else {
            return Err(explain::unsupported());
        };
        let plans = self.queries.plans(catalog, &self.parameter_types)?;
        let [
            Bound {
                kind: Kind::Column(col),
                ty,
                ..
            },
        ] = plans[0].projections.as_slice()
        else {
            return Err(explain::unsupported());
        };
        if query.filter.is_some() || !matches!(ty, Type::Int2 | Type::Int4 | Type::Int8) {
            return Err(explain::unsupported());
        }
        let source = table(catalog, relation)?;
        let key = source.columns.get(*col).ok_or_else(explain::unsupported)?;
        let (q, i) = if *outer >= self.target_len {
            ("excluded", *outer - self.target_len)
        } else {
            (alias, *outer)
        };
        let field = self.schema.get(i).ok_or_else(explain::unsupported)?;
        let condition = format!(
            "({} = {}.{})",
            regclass::quote(&key.name),
            regclass::quote(q),
            regclass::quote(&field.name)
        );
        let mut label = regclass::quote(&relation.name);
        if let Some(name) = inner_alias {
            label.push(' ');
            label.push_str(&regclass::quote(name));
        }
        let mut lines = vec!["  SubPlan 1".into()];
        let path = conflict_probe_index(source, *col, catalog);
        if let Some(index) = path {
            if !(context.scans.indexscan && context.scans.indexonlyscan) {
                return Err(explain::unsupported());
            }
            lines.push(format!(
                "    ->  Index Only Scan using {} on {label}",
                regclass::quote(index)
            ));
            lines.push(format!("          Index Cond: {condition}"));
        } else {
            lines.push(format!("    ->  Seq Scan on {label}"));
            lines.push(format!("          Filter: {condition}"));
        }
        Ok(Some(lines))
    }
    pub(super) fn conflict_filter(&self, alias: &str) -> Result<Option<String>> {
        let Some(filter) = &self.filter else {
            return Ok(None);
        };
        if let Kind::Is(inner, None, negate) = &filter.kind
            && let Kind::Row(fields) = &inner.kind
            && fields.len() == self.target_len
        {
            for (name, start) in [(alias, 0), ("excluded", self.target_len)] {
                if inner.label == name
                    && fields
                        .iter()
                        .enumerate()
                        .all(|(i, f)| matches!(f.kind,Kind::Column(slot) if slot == i+start))
                {
                    let op = if *negate { "IS NOT NULL" } else { "IS NULL" };
                    return Ok(Some(format!("({}.* {op})", regclass::quote(name))));
                }
            }
        }
        let Kind::Binary(op, left, right) = &filter.kind else {
            return Err(explain::unsupported());
        };
        let op = match op.as_str() {
            "!=" => "<>",
            "=" | "<>" | "<" | ">" | "<=" | ">=" => op.as_str(),
            _ => return Err(explain::unsupported()),
        };
        let operand = |expr: &Bound| -> Result<String> {
            Ok(match &expr.kind {
                Kind::Column(slot) => {
                    let (qualifier, i) = if *slot >= self.target_len {
                        ("excluded", *slot - self.target_len)
                    } else {
                        (alias, *slot)
                    };
                    let column = self.schema.get(i).ok_or_else(explain::unsupported)?;
                    format!(
                        "{}.{}",
                        regclass::quote(qualifier),
                        regclass::quote(&column.name)
                    )
                }
                Kind::Literal(Value::Text(value)) if expr.ty == Type::Text => {
                    format!("'{}'::text", value.replace("'", "''"))
                }
                Kind::Literal(Value::Integer(value)) if expr.ty == Type::Int4 => value.to_string(),
                _ => return Err(explain::unsupported()),
            })
        };
        Ok(Some(format!(
            "({} {op} {})",
            operand(left)?,
            operand(right)?
        )))
    }

    pub(in super::super) fn prepare(
        statement: Statement,
        catalog: &Catalog,
        initial: Option<&[Type]>,
        binding: BindingContext,
    ) -> Result<Self> {
        Self::prepare_inner(statement, catalog, initial, binding, false)
    }

    pub(super) fn prepare_conflict(
        statement: Statement,
        catalog: &Catalog,
        binding: BindingContext,
    ) -> Result<Self> {
        Self::prepare_inner(statement, catalog, None, binding, true)
    }

    fn prepare_inner(
        statement: Statement,
        catalog: &Catalog,
        initial: Option<&[Type]>,
        binding: BindingContext,
        conflict: bool,
    ) -> Result<Self> {
        let Statement::Mutation(mut target, assignments, filter, mut scope, queries) = statement
        else {
            unreachable!("expected UPDATE or DELETE")
        };
        require_writable_with_path(&target, binding.search_path, "relation")?;
        catalog.require_ordinary(&target.name)?;
        let table = table_with_path(catalog, &target, binding.search_path)?;
        target.schema = Some("public".into());
        let mut binding = binding.with_enums(catalog.enum_types());
        binding.routines = Some(catalog.routine_registry());

        // SET, WHERE and RETURNING share a single parameter inference context.
        let deleting = assignments.is_none();
        let (names, expressions): (Vec<_>, Vec<_>) =
            assignments.unwrap_or_default().into_iter().unzip();
        for (name, expr) in names.iter().zip(&expressions) {
            if let Some(i) = table.columns.iter().position(|c| &c.name == name) {
                if !matches!(expr.kind, super::super::parser::ExprKind::Default) {
                    table.check_assignment(i, true)?;
                }
            }
        }
        let (returning_exprs, labels): (Vec<_>, Vec<_>) = scope.returning.into_iter().unzip();
        let mut inputs = [expressions, filter.into_iter().collect(), returning_exprs];
        let mut regclass_targets =
            regclass::resolve_rows(&mut inputs, &catalog.relation_names(), binding.search_path)?;
        let target_len = table.columns.len();
        let mut schema = table.columns.clone();
        let qualifier = scope.alias.unwrap_or_else(|| target.name.clone());
        let mut aliases = BTreeMap::new();
        if target.name != qualifier {
            aliases.insert(target.name.clone(), qualifier.clone());
        }
        for column in &mut schema {
            column.qualifier = Some(qualifier.clone());
        }
        if conflict {
            binding.ambiguous_excluded = qualifier == "excluded";
            schema.extend(table.columns.iter().cloned().map(|mut column| {
                column.qualifier = Some("excluded".into());
                column
            }));
        }
        if let Some(source) = &mut scope.from {
            regclass::source(
                source,
                &catalog.relation_names(),
                &mut regclass_targets,
                binding.search_path,
            )?;
            let plan = from_plan(source, &qualifier, catalog, binding)?;
            if target_len + plan.columns.len() > MAX_SOURCE_COLUMNS {
                return Err(limit("UPDATE FROM column limit exceeded"));
            }
            schema.extend(plan.columns);
        }
        let inference = if let Some(initial) = initial {
            Some(inference::attach_rows(&mut inputs, initial)?)
        } else {
            parameters::resolve_rows(&mut inputs, &[])?;
            None
        };
        let nested = WriteQueries::bind(
            queries,
            catalog,
            initial,
            inference.as_ref(),
            binding,
            &mut regclass_targets,
            conflict,
        )?;
        let mut binding = BindingContext {
            membership_types: &nested.types,
            ..binding
        };
        let [values, predicates, returning_exprs] = inputs;
        let mut assignments = if deleting {
            None
        } else {
            Some(update::bind(
                names.into_iter().zip(values).collect(),
                &schema,
                &aliases,
                table,
                binding,
            )?)
        };
        let mut predicates = predicates;
        let tid = !conflict
            && scope.from.is_none()
            && predicates
                .first_mut()
                .map(heap::requested)
                .transpose()?
                .unwrap_or(false);
        if tid {
            schema.push(heap::system_column(Some(qualifier.clone())))
        }
        let mut filter = predicates
            .first()
            .map(|expr| {
                bind::bind_with_aliases(expr, &schema, &aliases, binding)
                    .and_then(bind::boolean_expr)
            })
            .transpose()?;
        if tid {
            schema.pop();
        }
        // EXCLUDED is visible only while computing SET and WHERE.
        if conflict {
            schema.truncate(target_len);
            binding.ambiguous_excluded = false;
        }
        if let Some(c) = &scope.current {
            let (oid, _, _) = c.address.ok_or_else(|| {
                SqlError::new("0A000", "positioned update requires an active cursor")
            })?;
            if catalog.relation_oids.get(&target.name) != Some(&oid) || catalog.temporary.is_some()
            {
                return Err(SqlError::new(
                    "24000",
                    format!(
                        "cursor \"{}\" is not a simply updatable scan of table \"{}\"",
                        c.cursor, target.name
                    ),
                ));
            }
        }
        let mut returning = returning_exprs
            .into_iter()
            .zip(labels)
            .map(|(expr, alias)| {
                let mut bound = bind::bind_with_aliases(&expr, &schema, &aliases, binding)?;
                if let Some(name) = alias {
                    bound.label = name;
                }
                Ok(bound)
            })
            .collect::<Result<Vec<_>>>()?;
        if scope.current.as_ref().is_some_and(|c| c.returning_all) {
            returning = (0..target_len)
                .map(|i| Bound {
                    kind: Kind::Column(i),
                    ty: schema[i].ty,
                    label: schema[i].name.clone(),
                })
                .collect();
        }
        let parameter_types = if let Some(context) = inference {
            for (_, bound) in assignments.iter_mut().flatten() {
                inference::finish(bound)?;
            }
            if let Some(expr) = &mut filter {
                inference::finish(expr)?;
            }
            for expr in &mut returning {
                inference::finish(expr)?;
            }
            context.resolved_types()?
        } else {
            Vec::new()
        };
        Ok(Self {
            current: scope.current,
            oid: catalog.relation_oids.get(&target.name).copied(),
            target,
            schema,
            target_len,
            tid,
            from: scope.from.map(Box::new),
            assignments,
            filter,
            returning,
            parameter_types,
            regclass_targets,
            queries: nested,
        })
    }

    pub(in super::super) fn describe(&self) -> Vec<Column> {
        self.returning
            .iter()
            .map(|expr| Column {
                qualifier: None,
                name: expr.label.clone(),
                ty: expr.ty,
            })
            .collect()
    }

    pub(in super::super) fn validate_schema(&self, catalog: &Catalog) -> Result<()> {
        let target = table(catalog, &self.target)?;
        if self.oid != catalog.relation_oids.get(&self.target.name).copied()
            || target.columns.len() != self.target_len
            || target
                .columns
                .iter()
                .zip(&self.schema)
                .any(|(a, b)| a.name != b.name || a.ty != b.ty)
        {
            return Err(SqlError::new("0A000", "prepared write target changed"));
        }
        regclass::validate_targets(&self.regclass_targets, &catalog.relation_names())?;
        for expr in self
            .assignments
            .iter()
            .flatten()
            .map(|(_, expr)| expr)
            .chain(&self.filter)
        {
            bind::validate_enum_references(expr, catalog.enum_types())?;
        }
        Ok(())
    }

    fn source_rows(
        &self,
        catalog: &Catalog,
        target: &Table,
        values: &[Value],
        context: EvaluationContext,
    ) -> Result<Vec<Vec<Value>>> {
        let Some(source) = &self.from else {
            return Ok(vec![Vec::new()]);
        };
        let plan = from_plan(
            source,
            self.schema[0].qualifier.as_deref().unwrap(),
            catalog,
            self.queries.binding,
        )?;
        let expected = &self.schema[self.target_len..];
        if plan.columns.len() != expected.len()
            || plan
                .columns
                .iter()
                .zip(expected)
                .any(|(a, b)| a.name != b.name || a.ty != b.ty || a.qualifier != b.qualifier)
        {
            return Err(SqlError::new("0A000", "prepared UPDATE source changed"));
        }
        let mut rows = source_rows(&plan, 0, values, context)?;
        // A leading equality against a non-null literal can be checked
        // before visiting targets. Keep the entire predicate for recheck.
        if let Some((column, literal)) = self
            .filter
            .as_ref()
            .and_then(|e| source_equality(e, self.target_len))
        {
            rows.retain(|row| row.get(column) == Some(literal));
        }
        if rows.len().saturating_mul(target.rows.len()) > MAX_ROWS {
            return Err(limit("UPDATE FROM row pair limit exceeded"));
        }
        Ok(rows)
    }

    // A target row changes at most once. The matching source values stay
    // available for RETURNING even after triggers modify the target.
    fn matching_input<'a>(
        &self,
        old: &'a [Value],
        sources: &[Vec<Value>],
        values: &[Value],
        context: EvaluationContext,
    ) -> Result<Option<Cow<'a, [Value]>>> {
        let mut input = Cow::Borrowed(old);
        for source in sources {
            if !source.is_empty() {
                let row = input.to_mut();
                row.truncate(self.target_len);
                row.extend_from_slice(source);
            }
            if let Some(filter) = &self.filter {
                if bind::evaluate(filter, &input, values, context)? != Value::Bool(true) {
                    continue;
                }
            }
            return Ok(Some(input));
        }
        Ok(None)
    }

    pub(in super::super) fn execute(
        &self,
        catalog: &mut Catalog,
        values: &[Value],
        context: EvaluationContext,
    ) -> Result<Output> {
        self.execute_matching(catalog, values, context, None)
            .map(|(output, _)| output)
    }

    pub(super) fn execute_matching(
        &self,
        catalog: &mut Catalog,
        values: &[Value],
        context: EvaluationContext,
        conflict: Option<(usize, Vec<Value>)>,
    ) -> Result<(Output, usize)> {
        self.validate_schema(catalog)?;
        let updating = self.assignments.is_some();
        if rules::suppress(
            table(catalog, &self.target)?,
            &self.target.name,
            if updating {
                rules::Event::Update
            } else {
                rules::Event::Delete
            },
            !self.returning.is_empty(),
        )? {
            return Ok((
                Output::command(if updating { "UPDATE 0" } else { "DELETE 0" }),
                0,
            ));
        }
        if conflict.is_none() && catalog.has_children(&self.target.name) {
            return Err(SqlError::new(
                "0A000",
                "UPDATE and DELETE on inheritance parents are not supported",
            ));
        }
        parameters::validate(&self.parameter_types, values)?;
        let relations = catalog.relation_names();
        let exclusion_context = context;
        let context = context.with_relations(&relations);
        let plans = self.queries.plans(catalog, &self.parameter_types)?;
        let inputs = membership::Inputs::new(&plans, None);
        let context = EvaluationContext {
            memberships: Some(&inputs),
            ..context
        };
        let target = table(catalog, &self.target)?;
        let (only, sources) = match conflict {
            Some((position, proposed)) => (Some(position), vec![proposed]),
            None => (None, self.source_rows(catalog, target, values, context)?),
        };
        let name = &self.target.name;
        let generation = generated::Plan::compile(&target.columns, &target.defaults)?;
        let checks = checks::compile(&target.checks, &target.columns)?;
        let mut rows = Vec::with_capacity(target.rows.len());
        let mut updated = Vec::new();
        let mut layout = target.layout().into_owned();
        let locations = std::mem::take(&mut layout.live);
        let mut scanned = 0;
        let positioned = if let Some(c) = &self.current {
            let (_, block, offset) = c.address.expect("bound cursor");
            let mut directory = locations.iter().copied().enumerate().collect::<Vec<_>>();
            directory.sort_unstable_by_key(|p| p.1);
            Some(
                directory
                    .binary_search_by_key(&(block, offset), |p| p.1)
                    .ok()
                    .map(|i| directory[i].0),
            )
        } else {
            None
        };
        let mut appended = Vec::new();
        let mut output = Output::command("");
        output.columns = self.describe();
        let mut count = 0;
        let mut after_rows = Vec::new();
        let transition = updating && only.is_none() && triggers::has_transition(target);
        let after = triggers::has_after(target);
        let mut retained = 0;
        let mut projected = 0;
        let mut keys = self
            .assignments
            .as_ref()
            .map(|_| write::UniqueKeys::new(target, true))
            .transpose()?;
        for (position, old) in target.rows.iter().enumerate() {
            let mut projected_old = Cow::Borrowed(old.as_slice());
            if generation.has_virtual() {
                generation.project(projected_old.to_mut(), true)?;
            }
            let old = projected_old.as_ref();
            let mut input_row = Cow::Borrowed(old);
            let input = if only.is_none_or(|i| i == position)
                && positioned.is_none_or(|i| i == Some(position))
            {
                scanned += 1;
                if self.tid {
                    let (b, o) = locations[position];
                    input_row.to_mut().push(Value::Tid(b, o));
                }
                self.matching_input(&input_row, &sources, values, context)?
            } else {
                None
            };
            let mut changed = true;
            let mut replacement = None;
            if let (Some(input), Some(assignments)) = (&input, &self.assignments) {
                let mut new = update::apply(assignments, input, self.target_len, values, context)?;
                generation.project(&mut new, false)?;
                generation.project(&mut new, true)?;
                changed = triggers::retain(
                    catalog,
                    target,
                    &mut new,
                    context,
                    Some(triggers::Update { old, assignments }),
                    "UPDATE",
                    false,
                )?;
                if changed {
                    for &i in &target.not_null {
                        if new[i] == Value::Null {
                            return Err(SqlError::new(
                                "23502",
                                format!(
                                    "null value in column \"{}\" of relation \"{name}\" violates not-null constraint",
                                    target.columns[i].name
                                ),
                            ).detail(checks::failing_row(&new)));
                        }
                    }
                    checks::enforce(&checks, &new, name)?;
                    catalog.check_partition_leaf(name, &new)?;
                    if let Some(keys) = &mut keys {
                        keys.replace(old, &new)?;
                    }
                    for index in target.gist_indexes.iter().filter(|i| i.exclusion) {
                        index.check_update(target, position, &new, context)?;
                    }
                    target.check_plain_width(&new)?;
                    replacement = Some(new);
                }
            }
            if input.is_some() && self.assignments.is_none() && !target.triggers.is_empty() {
                changed = triggers::retain(
                    catalog,
                    target,
                    &mut old.to_vec(),
                    context,
                    None,
                    "DELETE",
                    false,
                )?;
            }
            let row = replacement.as_deref().unwrap_or(old);
            if let Some(input) = input.filter(|_| changed) {
                if !self.returning.is_empty() {
                    if let Some(tx) = context.txid {
                        tx.returning_row();
                    }
                }
                count += 1;
                if after || transition {
                    after_rows.push(row.to_vec());
                }
                if !self.returning.is_empty() {
                    let mut result = Vec::with_capacity(self.returning.len());
                    let mut projection = Cow::Borrowed(row);
                    if input.len() > self.target_len {
                        projection
                            .to_mut()
                            .extend_from_slice(&input[self.target_len..]);
                    }
                    for expr in &self.returning {
                        let value = bind::evaluate(expr, &projection, values, context)?;
                        projected =
                            write::budget(projected, value.bytes() + std::mem::size_of::<Value>())?;
                        result.push(value);
                    }
                    output.rows.push(result);
                }
                if self.assignments.is_none() {
                    continue;
                }
            }
            for value in row {
                retained = write::budget(retained, value.bytes())?;
            }
            let append = (self.from.is_some() || only.is_some()) && replacement.is_some();
            let tid = if let Some(new) = &replacement {
                let tid = layout.replacement(
                    locations[position],
                    &target.columns,
                    new,
                    target.options.as_deref(),
                );
                layout.links.push((locations[position], tid));
                tid
            } else {
                locations[position]
            };
            if append {
                appended.push(tid)
            } else {
                layout.live.push(tid)
            }
            let mut stored = replacement.unwrap_or_else(|| old.to_vec());
            generation.clear_virtual(&mut stored);
            if append {
                updated.push(stored);
            } else {
                rows.push(stored);
            }
        }
        // UPDATE FROM and ON CONFLICT scans encounter replacement tuples last.
        rows.append(&mut updated);
        drop(keys);
        let deleting = self.assignments.is_none();
        let command = if deleting { "DELETE" } else { "UPDATE" };
        output.tag = if only.is_some() {
            format!("INSERT 0 {count}")
        } else {
            format!("{command} {count}")
        };
        if count > 0 {
            delete::check_references(catalog, name, &rows, deleting)?;
            for row in &mut after_rows {
                triggers::retain(catalog, target, row, context, None, command, true)?;
            }
            drop(plans);
            let mut candidate = catalog.clone();
            let table = candidate
                .tables
                .get_mut(name)
                .expect("validated public table");
            layout.live.append(&mut appended);
            table.heap = Some(Box::new(layout));
            table.rows = rows.into();
            table.rebuild_index_data(EvaluationContext::default(), true)?;
            for index in table.gist_indexes.iter().filter(|i| i.exclusion) {
                index.recheck(table, exclusion_context)?;
            }
            candidate.validate()?;
            if transition {
                triggers::after_update(&candidate, name, &after_rows, exclusion_context)?;
            }
            *catalog = candidate;
        } else if transition {
            triggers::after_update(catalog, name, &[], exclusion_context)?;
        }
        output.relations = relations;
        if let Some(c) = self.current.as_ref().filter(|c| c.analyze) {
            let mut lines = Vec::new();
            let relation = regclass::quote(name);
            let returned = output.rows.len();
            explain::node(
                &mut lines,
                0,
                &format!("Update on {relation} (actual rows={returned}.00 loops=1)"),
            );
            explain::node(
                &mut lines,
                1,
                &format!("Tid Scan on {relation} (actual rows={scanned}.00 loops=1)"),
            );
            explain::detail(
                &mut lines,
                1,
                "TID Cond",
                &format!("CURRENT OF {}", regclass::quote(&c.cursor)),
            );
            return Ok((explain::output(lines), count));
        }
        Ok((output, count))
    }
}

impl Table {
    pub(super) fn rebuild_indexes(&mut self) -> Result<()> {
        self.rebuild_with_context(EvaluationContext::default())
    }
    pub(super) fn rebuild_with_context(&mut self, context: EvaluationContext) -> Result<()> {
        self.rebuild_index_data(context, false)
    }
    fn rebuild_index_data(&mut self, context: EvaluationContext, mutation: bool) -> Result<()> {
        let mut retained = self.rows.bytes();
        for mut index in std::mem::take(&mut self.ordered_indexes) {
            index.rebuild_with_context(self, context)?;
            retained = write::budget(retained, index.bytes())?;
            self.ordered_indexes.push(index);
        }
        for index in std::mem::take(&mut self.gin_indexes) {
            let rebuilt = index.rebuild(self)?;
            retained = write::budget(retained, rebuilt.bytes())?;
            self.gin_indexes.push(rebuilt);
        }
        for index in &mut self.gist_indexes {
            retained = write::budget(retained, index.bytes(self.rows.len()))?;
            index.invalidate();
        }
        for index in std::mem::take(&mut self.brin_indexes) {
            let mut rebuilt = index.rebuilt(self)?;
            if mutation {
                rebuilt.preserve_pending(&index);
            }
            retained = write::budget(retained, rebuilt.bytes())?;
            self.brin_indexes.push(rebuilt);
        }
        Ok(())
    }
}

// Prefer the newest equally applicable bootstrap-cost B-tree path.
fn conflict_probe_index<'a>(source: &'a Table, col: usize, catalog: &Catalog) -> Option<&'a str> {
    let primary = source
        .primary_key
        .iter()
        .filter(|p| p.columns.first() == Some(&col))
        .map(|p| p.name.as_str());
    let unique = source
        .unique_indexes
        .iter()
        .filter(|k| {
            k.predicate.is_none()
                && k.constraint != Some(table_key::Kind::Exclusion)
                && k.attributes().first() == Some(&(col + 1))
        })
        .map(|k| k.name.as_str());
    let ordered = source
        .ordered_indexes
        .iter()
        .filter(|k| {
            k.predicate.is_none()
                && k.columns.first() == Some(&col)
                && !k.order.as_deref().is_some_and(|o| o[0].lower)
        })
        .map(|k| k.name.as_ref());
    primary
        .chain(unique)
        .chain(ordered)
        .max_by_key(|name| catalog.relation_oids.get(*name).copied())
}

fn source_equality(mut e: &Bound, target_width: usize) -> Option<(usize, &Value)> {
    while let Kind::Binary(op, left, _) = &e.kind {
        if op != "and" {
            break;
        }
        e = left;
    }
    let Kind::Binary(op, a, b) = &e.kind else {
        return None;
    };
    if op != "="
        || a.ty != b.ty
        || !matches!(
            a.ty,
            Type::Int2 | Type::Int4 | Type::Int8 | Type::Name | Type::Text
        )
    {
        return None;
    }
    match (&a.kind, &b.kind) {
        (Kind::Column(slot), Kind::Literal(value)) | (Kind::Literal(value), Kind::Column(slot))
            if *value != Value::Null =>
        {
            Some((slot.checked_sub(target_width)?, value))
        }
        _ => None,
    }
}
