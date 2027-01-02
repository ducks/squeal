use super::*;
use crate::sql::{
    Column, EvaluationContext, PreparedStatement, Type, Value, array, bind, clock,
    parser::{Expr, Select, SqlPrepared},
    prepared::Plan,
    regtype,
};
type Result<T> = std::result::Result<T, SqlError>;

pub(super) struct Entry {
    sql: String,
    plan: PreparedStatement,
    raw_select: Option<Box<Select>>,
    sequence_path: String,
    local: bool,
    time: i64,
    generic: i64,
    custom: i64,
    custom_cost: f64,
}
impl Entry {
    fn record(&mut self, custom_cost: Option<f64>) {
        if let Some(cost) = custom_cost {
            self.custom = self.custom.saturating_add(1);
            self.custom_cost += cost;
        } else {
            self.generic = self.generic.saturating_add(1);
        }
    }
}
fn types(items: impl Iterator<Item = Type>, context: EvaluationContext) -> Value {
    let values: Vec<_> = items
        .map(|t| Value::Text(regtype::output(t.oid() as u32, context)))
        .collect();
    let dimensions = if values.is_empty() {
        vec![]
    } else {
        vec![array::Dimension {
            lower: 1,
            length: values.len(),
        }]
    };
    Value::Text(array::output(
        &array::Array {
            element: array::Element::Text,
            dimensions,
            values,
        },
        context,
    ))
}
pub(super) fn view(
    select: &Select,
    catalog: &Catalog,
    entries: &BTreeMap<String, Entry>,
    context: EvaluationContext,
) -> Result<Option<Catalog>> {
    let mut sources = Default::default();
    engine::collect_query_sources(select, &mut sources)?;
    if !sources
        .iter()
        .any(|n| n.catalog_visible() && n.name == "pg_prepared_statements")
    {
        return Ok(None);
    }
    let relations = catalog.relation_names();
    let context = context.with_relations(&relations);
    let rows = entries
        .iter()
        .map(|(name, e)| {
            let params = e.plan.parameter_types();
            let results = e.plan.describe();

            vec![
                Value::Text(name.clone()),
                Value::Text(e.sql.clone()),
                Value::Timestamptz(e.time),
                types(params.iter().copied(), context),
                if e.plan.returns_rows() {
                    types(results.iter().map(|c| c.ty), context)
                } else {
                    Value::Null
                },
                Value::Bool(true),
                Value::Integer(e.generic),
                Value::Integer(e.custom),
            ]
        })
        .collect();
    Ok(Some(catalog.with_sql_prepared(rows)))
}

fn arguments(
    name: &str,
    params: &[Type],
    args: &[Expr],
    context: EvaluationContext,
) -> Result<Vec<Value>> {
    if params.len() != args.len() {
        return Err(SqlError::new(
            "42601",
            format!("wrong number of parameters for prepared statement \"{name}\""),
        )
        .detail(format!(
            "Expected {} parameters but got {}.",
            params.len(),
            args.len()
        )));
    }
    params
        .iter()
        .zip(args)
        .enumerate()
        .map(|(i, (&ty, arg))| {
            let input = bind::bind_with_context(arg, &[], context.into())?;
            let column = Column {
                name: format!("${}", i + 1),
                qualifier: None,
                ty,
            };
            engine::validate_assignment(&input, &column, arg.position).map_err(|_| {
                SqlError::new(
                    "42804",
                    format!(
                        "parameter {} of type {} cannot be coerced to the expected type {}",
                        column.name,
                        input.ty.display_name(),
                        ty.display_name()
                    ),
                )
                .at(arg.position)
                .hint("You will need to rewrite or cast the expression.")
            })?;
            let bound = bind::coerce_with_context(input, ty, context.into())?;
            bind::evaluate(&bound, &[], &[], context)
        })
        .collect()
}
fn missing(name: &str) -> SqlError {
    SqlError::new(
        "26000",
        format!("prepared statement \"{name}\" does not exist"),
    )
}

impl Session {
    pub(in crate::sql) fn prepared_select(&self, name: &str) -> Result<Select> {
        let entry = self.prepared.get(name).ok_or_else(|| missing(name))?;
        let Plan::Select { syntax, .. } = &entry.plan.plan else {
            return Err(SqlError::new("42809", "prepared statement is not a SELECT"));
        };
        Ok(syntax.clone())
    }

    // Keep costs in sequential tuple visits. The optimizer charge per
    // custom plan approximates 1000 operator evaluations per relation
    // plus the query itself, allowing for page and tuple scan costs.
    async fn choose_custom(
        &mut self,
        name: &str,
        plan: &mut PreparedStatement,
        values: &[Value],
        local: bool,
    ) -> Result<Option<f64>> {
        let mode = self.settings.plan_cache_mode();
        if values.is_empty() || mode == "force_generic_plan" {
            return Ok(None);
        }
        let entry = &self.prepared[name];
        let compare = mode == "auto" && entry.custom >= 5;
        let average = entry.custom_cost / (entry.custom.max(1) as f64);
        if !matches!(plan.plan, Plan::Select { .. }) {
            return Ok(if compare { None } else { Some(1.) });
        }
        let context = self.command_context();
        let mut choose = |catalog: &Catalog| -> Result<Option<f64>> {
            if compare && plan.rebind_select(catalog)?.cached_cost(context) < average {
                return Ok(None);
            }
            plan.specialize(values);
            let cost = plan.rebind_select(catalog)?.cached_cost(context);
            Ok(Some(cost + 300.0))
        };
        if local {
            choose(self.local_catalog().unwrap_or(&Catalog::default()))
        } else {
            self.prepare_extended(choose).await
        }
    }

    // Keep the published descriptor from PREPARE. Re-resolving syntax on
    // a per-execution copy lets rebind_select check that descriptor even
    // when the current search path points to a different physical table.
    async fn current_plan(&mut self, name: &str) -> Result<(PreparedStatement, bool)> {
        let entry = self.prepared.get(name).ok_or_else(|| missing(name))?;
        let mut plan = entry.plan.clone();
        if let (Some(raw), Plan::SequenceCall(call)) = (&entry.raw_select, &plan.plan) {
            // A new relation shadowing a live cached regclass does not
            // invalidate it. Drop or a path change requires fresh binding.
            let raw = (**raw).clone();
            let path = self.settings.search_path().to_owned();
            if entry.sequence_path == path
                && (self
                    .local_catalog()
                    .is_some_and(|c| call.validate(c).is_ok())
                    || self
                        .prepare_extended(|c| Ok(call.validate(c).is_ok()))
                        .await?)
            {
                return Ok((plan, false));
            }
            let rebound = if let Some(call) = self.local_sequence_call(&raw)? {
                PreparedStatement::from_sequence(call)
            } else {
                let mut stmt = Statement::Select(raw);
                let binding = self.evaluation_context().into();
                self.prepare_extended(|catalog| {
                    catalog.scope_statement(&mut stmt, &path)?;
                    PreparedStatement::prepare_with_context(stmt, catalog, &[], binding)
                })
                .await
                .map_err(|mut error| {
                    error.position = None;
                    error
                })?
            };
            if !matches!(rebound.plan, Plan::SequenceCall(_)) {
                return Err(SqlError::new(
                    "0A000",
                    "cached plan must not change result type",
                ));
            }
            let entry = self
                .prepared
                .get_mut(name)
                .expect("existing prepared query");
            entry.plan = rebound.clone();
            entry.sequence_path = path;
            return Ok((rebound, false));
        }
        let (
            Some(raw),
            Plan::Select {
                syntax,
                binding,
                regclass_targets,
                ..
            },
        ) = (&entry.raw_select, &mut plan.plan)
        else {
            return Ok((plan, entry.local));
        };
        if !regclass_targets.is_empty() {
            return Ok((plan, entry.local));
        }
        let mut stmt = Statement::Select((**raw).clone());
        let local = self.uses_temporary(&mut stmt)?;
        if !local {
            let path = self.settings.search_path().to_owned();
            self.prepare_extended(|catalog| catalog.scope_statement(&mut stmt, &path))
                .await?;
        }
        let Statement::Select(q) = stmt else {
            unreachable!()
        };
        *syntax = q;
        binding.search_path = self.evaluation_context().search_path;
        Ok((plan, local))
    }

    pub(super) async fn sql_prepared(
        &mut self,
        cmd: SqlPrepared,
        sql: &str,
    ) -> Result<(Output, Option<SqlError>)> {
        if self.status() == b'E' {
            return Err(Self::aborted());
        }
        if self.switched_role().is_some() {
            let allowed = match &cmd {
                SqlPrepared::Prepare(_, types, stmt) if types.is_empty() => {
                    matches!(&**stmt,Statement::Select(q) if q.simple_series())
                }
                SqlPrepared::Execute(name, args, Some(_)) if args.is_empty() => {
                    self.prepared_select(name)?.simple_series()
                }
                _ => false,
            };
            if !allowed {
                return Err(temporary::outside_role_scope());
            }
        }
        let idle = matches!(self.ownership, Ownership::Idle);
        let result = match cmd {
            SqlPrepared::Prepare(name, initial, mut stmt) => {
                if self.prepared.contains_key(&name) {
                    return Err(SqlError::new(
                        "42P05",
                        format!("prepared statement \"{name}\" already exists"),
                    ));
                }
                if self.prepared.len() >= 128
                    || sql.len() + self.prepared.values().map(|e| e.sql.len()).sum::<usize>()
                        > 1024 * 1024
                {
                    return Err(SqlError::new(
                        "54000",
                        "SQL prepared statement limit exceeded",
                    ));
                }
                let raw_select = match &*stmt {
                    Statement::Select(q) => Some(Box::new(q.clone())),
                    _ => None,
                };
                let path = self.settings.search_path().to_owned();
                let local = self.uses_temporary(&mut stmt)?;
                let binding = self.evaluation_context().into();
                let sequence = if let Some(query) = raw_select.as_deref() {
                    self.local_sequence_call(query)?
                } else {
                    None
                };
                let plan = if let Some(call) = sequence {
                    if !initial.is_empty() {
                        return Err(SqlError::new(
                            "0A000",
                            "sequence function parameters are not supported",
                        ));
                    }
                    PreparedStatement::from_sequence(call)
                } else if local {
                    if !matches!(*stmt, Statement::Select(..)) {
                        return Err(temporary::unsupported());
                    }
                    PreparedStatement::prepare_with_context(
                        *stmt,
                        self.local_catalog().ok_or_else(temporary::unsupported)?,
                        &initial,
                        binding,
                    )?
                } else {
                    self.prepare_extended(|catalog| {
                        if raw_select.is_some() {
                            catalog.scope_statement(&mut stmt, &path)?;
                        }
                        PreparedStatement::prepare_with_context(*stmt, catalog, &initial, binding)
                    })
                    .await?
                };
                if matches!(plan.plan, Plan::Utility(_)) {
                    return Err(SqlError::new("0A000", "unsupported SQL prepared utility"));
                }
                self.prepared.insert(
                    name,
                    Entry {
                        sql: sql.to_owned(),
                        plan,
                        raw_select,
                        sequence_path: path,
                        local,
                        time: clock::MessageTime::now()?.micros(),
                        generic: 0,
                        custom: 0,
                        custom_cost: 0.,
                    },
                );
                (Output::command("PREPARE"), None)
            }
            SqlPrepared::Deallocate(name) => {
                if let Some(name) = name {
                    self.prepared.remove(&name).ok_or_else(|| missing(&name))?;
                } else {
                    self.prepared.clear()
                }
                (Output::command("DEALLOCATE"), None)
            }
            SqlPrepared::Explain(name, args) => {
                let (mut plan, local) = self.current_plan(&name).await?;
                let relations = self.relation_names().await?;
                let context = self.command_context().with_relations(&relations);
                let values = arguments(&name, plan.parameter_types(), &args, context)?;
                let custom = self.choose_custom(&name, &mut plan, &values, local).await?;
                let Plan::Select { syntax: query, .. } = &plan.plan else {
                    return Err(SqlError::new("42809", "prepared statement is not a SELECT"));
                };
                let output = if !values.is_empty() {
                    let explain =
                        |catalog: &Catalog| plan.rebind_select(catalog)?.explain_cached(context);
                    let out = if local {
                        explain(self.local_catalog().unwrap_or(&Catalog::default()))?
                    } else {
                        self.prepare_extended(explain).await?
                    };
                    (out, None)
                } else {
                    if local {
                        plan.revalidate(self.local_catalog().unwrap_or(&Catalog::default()))?;
                    } else {
                        self.revalidate_statement(&plan).await?;
                    }
                    self.execute_statement(Statement::Explain(
                        query.clone(),
                        false,
                        crate::sql::parser::ExplainMode::Plan,
                    ))
                    .await?
                };
                let entry = self.prepared.get_mut(&name).unwrap();
                entry.record(custom);
                output
            }
            SqlPrepared::Execute(name, args, into) => {
                let (mut plan, local) = self.current_plan(&name).await?;
                let relations = self.relation_names().await?;
                let context = self.command_context().with_relations(&relations);
                let values = arguments(&name, plan.parameter_types(), &args, context)?;
                let custom = self.choose_custom(&name, &mut plan, &values, local).await?;
                let output = if local {
                    if into.is_some() {
                        return Err(temporary::unsupported());
                    }
                    // An empty local catalog still participates in analysis when the
                    // last temporary relation was dropped after PREPARE.
                    let empty = Catalog::default();
                    let catalog = self.local_catalog().unwrap_or(&empty);
                    let local_names = catalog.relation_names();
                    let rows = plan
                        .execute_select(catalog, &values, context.with_relations(&local_names))
                        .map_err(|mut error| {
                            error.position = None;
                            error
                        })?;
                    (rows, None)
                } else if let Some((target, aliases, data)) = into {
                    let Plan::Select { syntax: query, .. } = &plan.plan else {
                        return Err(SqlError::new("42809", "prepared statement is not a SELECT"));
                    };
                    self.revalidate_statement(&plan).await?;
                    let parameters = plan.parameter_types().iter().copied().zip(values).collect();
                    self.execute_statement(Statement::CreateAs(
                        target,
                        aliases,
                        Box::new(query.clone()),
                        data,
                        parameters,
                    ))
                    .await?
                } else {
                    self.execute_bound(&plan, &values, None).await?
                };
                let entry = self.prepared.get_mut(&name).unwrap();
                entry.record(custom);
                output
            }
        };
        if idle {
            self.sync().await?;
        }
        Ok(result)
    }
}
