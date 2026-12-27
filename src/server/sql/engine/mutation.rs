use super::super::{inference, parameters, regclass};
use super::*;

#[derive(Clone)]
pub(crate) struct Mutation {
    target: RelationName,
    oid: Option<u32>,
    schema: Vec<Column>,
    assignments: Option<Vec<(usize, Bound)>>,
    filter: Option<Bound>,
    returning: Vec<usize>,
    pub(in super::super) parameter_types: Vec<Type>,
    regclass_targets: Vec<u32>,
}

impl Mutation {
    pub(in super::super) fn prepare(
        statement: Statement,
        catalog: &Catalog,
        initial: Option<&[Type]>,
        binding: BindingContext,
    ) -> Result<Self> {
        let Statement::Mutation(mut target, assignments, filter, returning) = statement else {
            unreachable!("expected UPDATE or DELETE")
        };
        require_writable_with_path(&target, binding.search_path, "relation")?;
        let table = table_with_path(catalog, &target, binding.search_path)?;
        target.schema = Some("public".into());
        let mut binding = binding.with_enums(catalog.enum_types());
        binding.routines = Some(catalog.routine_registry());

        // SET and WHERE must share a single parameter inference context.
        let deleting = assignments.is_none();
        let (names, expressions): (Vec<_>, Vec<_>) =
            assignments.unwrap_or_default().into_iter().unzip();
        let mut inputs = [expressions, filter.into_iter().collect()];
        let regclass_targets =
            regclass::resolve_rows(&mut inputs, &catalog.relation_names(), binding.search_path)?;
        let inference = if let Some(initial) = initial {
            Some(inference::attach_rows(&mut inputs, initial)?)
        } else {
            parameters::resolve_rows(&mut inputs, &[])?;
            None
        };
        let [values, predicates] = inputs;
        let mut assignments = if deleting {
            None
        } else {
            Some(update::bind(
                names.into_iter().zip(values).collect(),
                &table.columns,
                binding,
            )?)
        };
        let mut filter = predicates
            .first()
            .map(|expr| {
                bind::bind_with_context(expr, &table.columns, binding).and_then(bind::boolean_expr)
            })
            .transpose()?;
        let parameter_types = if let Some(context) = inference {
            for (_, bound) in assignments.iter_mut().flatten() {
                inference::finish(bound)?;
            }
            if let Some(expr) = &mut filter {
                inference::finish(expr)?;
            }
            context.resolved_types()?
        } else {
            Vec::new()
        };
        let returning = returning
            .iter()
            .map(|name| {
                table
                    .columns
                    .iter()
                    .position(|column| &column.name == name)
                    .ok_or_else(|| {
                        SqlError::new("42703", format!("column \"{name}\" does not exist"))
                    })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            oid: catalog.relation_oids.get(&target.name).copied(),
            target,
            schema: table.columns.clone(),
            assignments,
            filter,
            returning,
            parameter_types,
            regclass_targets,
        })
    }

    pub(in super::super) fn describe(&self) -> Vec<Column> {
        self.returning
            .iter()
            .map(|&i| Column {
                qualifier: None,
                ..self.schema[i].clone()
            })
            .collect()
    }

    pub(in super::super) fn validate_schema(&self, catalog: &Catalog) -> Result<()> {
        let target = table(catalog, &self.target)?;
        if self.oid != catalog.relation_oids.get(&self.target.name).copied()
            || target.columns.len() != self.schema.len()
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

    pub(in super::super) fn execute(
        &self,
        catalog: &mut Catalog,
        values: &[Value],
        context: EvaluationContext,
    ) -> Result<Output> {
        self.validate_schema(catalog)?;
        parameters::validate(&self.parameter_types, values)?;
        let relations = catalog.relation_names();
        let context = context.with_relations(&relations);
        let target = table(catalog, &self.target)?;
        let name = &self.target.name;
        let checks = checks::compile(&target.checks, &target.columns)?;
        let mut rows = Vec::with_capacity(target.rows.len());
        let mut output = Output::command("");
        output.columns = self.describe();
        let mut count = 0;
        let mut retained = 0;
        let mut projected = 0;
        let mut keys = self
            .assignments
            .as_ref()
            .map(|_| write::UniqueKeys::new(target))
            .transpose()?;
        for old in &target.rows {
            let matched = match &self.filter {
                Some(expr) => bind::evaluate(expr, old, values, context)? == Value::Bool(true),
                None => true,
            };
            let mut changed = matched;
            let mut replacement = None;
            if let (true, Some(assignments)) = (matched, &self.assignments) {
                let new = update::apply(assignments, old, values, context)?;
                changed = triggers::retain(catalog, target, &new, context, Some(assignments))?;
                if changed {
                    for &i in &target.not_null {
                        if new[i] == Value::Null {
                            return Err(SqlError::new(
                                "23502",
                                format!(
                                    "null value in column \"{}\" of relation \"{name}\" violates not-null constraint",
                                    target.columns[i].name
                                ),
                            ));
                        }
                    }
                    checks::enforce(&checks, &new, name)?;
                    if let Some(keys) = &mut keys {
                        keys.replace(old, &new)?;
                    }
                    replacement = Some(new);
                }
            }
            let row = replacement.as_ref().unwrap_or(old);
            if changed {
                count += 1;
                if !self.returning.is_empty() {
                    let mut result = Vec::with_capacity(self.returning.len());
                    for &i in &self.returning {
                        projected = write::budget(
                            projected,
                            row[i].bytes() + std::mem::size_of::<Value>(),
                        )?;
                        result.push(row[i].clone());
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
            rows.push(replacement.unwrap_or_else(|| old.clone()));
        }
        drop(keys);
        output.relations = relations;
        let deleting = self.assignments.is_none();
        let command = if deleting { "DELETE" } else { "UPDATE" };
        output.tag = format!("{command} {count}");
        if count > 0 {
            delete::check_references(catalog, name, &rows, deleting)?;
            let mut candidate = catalog.clone();
            let table = candidate
                .tables
                .get_mut(name)
                .expect("validated public table");
            table.rows = rows.into();
            table.rebuild_indexes()?;
            candidate.validate()?;
            *catalog = candidate;
        }
        Ok(output)
    }
}

impl Table {
    fn rebuild_indexes(&mut self) -> Result<()> {
        let mut retained = self.rows.bytes();
        for mut index in std::mem::take(&mut self.ordered_indexes) {
            index.rebuild(self)?;
            retained = write::budget(retained, index.bytes())?;
            self.ordered_indexes.push(index);
        }
        for index in std::mem::take(&mut self.gin_indexes) {
            let rebuilt = gin_array::Definition::build(index.name, &[index.column], self)?;
            retained = write::budget(retained, rebuilt.bytes())?;
            self.gin_indexes.push(rebuilt);
        }
        for index in std::mem::take(&mut self.brin_indexes) {
            let rebuilt = brin::Definition::build(index.name, &[index.column], self)?;
            retained = write::budget(retained, rebuilt.bytes())?;
            self.brin_indexes.push(rebuilt);
        }
        Ok(())
    }
}
