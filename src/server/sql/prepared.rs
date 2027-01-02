use super::parser::{Select, Statement};
use super::{Catalog, Column, Output, SqlError, Type, Value, engine, parameters};

#[derive(Clone)]
pub struct PreparedStatement {
    pub(super) plan: Plan,
    parameter_types: Vec<Type>,
    columns: Vec<Column>,
}

#[derive(Clone)]
pub(super) enum Plan {
    Select {
        syntax: Select,
        initial_types: Vec<Type>,
        regclass_targets: Vec<u32>,
        binding: super::BindingContext<'static>,
    },
    Mutation(engine::Mutation),
    Insert(engine::PreparedInsert),
    SequenceCall(super::sequence::call::Call),
    SessionCall(super::session_call::Call),
    Utility(Statement),
}

impl PreparedStatement {
    pub(super) fn specialize(&mut self, values: &[Value]) {
        use super::parser::ExprKind;
        if let Plan::Select {
            syntax,
            initial_types,
            ..
        } = &mut self.plan
            && let Some(filter) = &mut syntax.filter
            && let ExprKind::Binary(op, left, right) = &mut filter.kind
            && op == "="
            && matches!(left.kind, ExprKind::Column(..))
            && let ExprKind::Parameter(n, _) = right.kind
            && let Some(value @ Value::Integer(_)) = values.get(n.wrapping_sub(1))
        {
            right.kind = ExprKind::Literal(value.clone(), self.parameter_types[n - 1]);
            initial_types.clone_from(&self.parameter_types);
        }
    }

    pub(super) fn from_sequence(call: super::sequence::call::Call) -> Self {
        Self {
            parameter_types: vec![],
            columns: call.columns(),
            plan: Plan::SequenceCall(call),
        }
    }
    pub(super) fn bind_snapshot(
        &self,
        catalog: &Catalog,
        budget: usize,
    ) -> Result<Option<super::SelectSnapshot>, SqlError> {
        self.revalidate(catalog)?;
        match &self.plan {
            Plan::Select {
                syntax, binding, ..
            } => catalog
                .snapshot_for_select_with_path(syntax, budget, binding.search_path)
                .map(Some),
            _ => Ok(None),
        }
    }

    pub(crate) fn has_insert_subqueries(&self) -> bool {
        matches!(&self.plan, Plan::Insert(plan) if plan.has_subqueries())
    }

    pub(crate) fn returns_rows(&self) -> bool {
        !self.columns.is_empty() || matches!(self.plan, Plan::Select { .. })
    }

    pub fn is_transaction_exit(&self) -> bool {
        matches!(
            self.plan,
            Plan::Utility(
                Statement::Commit
                    | Statement::PrepareTransaction
                    | Statement::Rollback
                    | Statement::RollbackTo(_)
            )
        )
    }

    pub fn parameter_types(&self) -> &[Type] {
        &self.parameter_types
    }

    pub fn describe(&self) -> Vec<Column> {
        self.columns.clone()
    }

    pub fn validate_parameters(&self, values: &[Value]) -> Result<(), SqlError> {
        parameters::validate(&self.parameter_types, values)
    }

    #[cfg(test)]
    pub(super) fn prepare(
        statement: Statement,
        catalog: &Catalog,
        initial: &[Type],
    ) -> Result<Self, SqlError> {
        Self::prepare_with_context(
            statement,
            catalog,
            initial,
            super::BindingContext::default(),
        )
    }

    pub(super) fn prepare_with_context(
        statement: Statement,
        catalog: &Catalog,
        initial: &[Type],
        binding: super::BindingContext,
    ) -> Result<Self, SqlError> {
        super::parser::validate_enum_references(&statement, catalog.enum_types())?;
        for ty in initial {
            if !catalog.enum_type_valid(*ty) {
                return Err(SqlError::new("42704", "parameter enum type does not exist"));
            }
        }
        match statement {
            Statement::Select(mut syntax) => {
                if let Some(call) = super::session_call::Call::prepare(&syntax, Some(initial))? {
                    return Ok(Self {
                        parameter_types: call.parameter_types().to_vec(),
                        columns: call.columns(),
                        plan: Plan::SessionCall(call),
                    });
                }
                let regclass_targets = super::regclass::resolve_select(
                    &mut syntax,
                    &catalog.relation_names(),
                    binding.search_path,
                )?;
                if let Some(call) =
                    super::sequence::call::Call::prepare(&syntax, catalog, binding.search_path)?
                {
                    if !initial.is_empty() {
                        return Err(SqlError::new(
                            "0A000",
                            "sequence function parameters are not supported",
                        ));
                    }
                    return Ok(Self::from_sequence(call));
                }
                let bound = engine::prepare_select_with_inferred_parameters_with_context(
                    syntax.clone(),
                    catalog,
                    initial,
                    binding,
                )?;
                Ok(Self {
                    parameter_types: bound.parameter_types().to_vec(),
                    columns: bound.describe(),
                    plan: Plan::Select {
                        syntax,
                        initial_types: initial.to_vec(),
                        regclass_targets,
                        binding: binding.without_enums(),
                    },
                })
            }
            statement @ Statement::Mutation(..) => {
                let plan = engine::Mutation::prepare(statement, catalog, Some(initial), binding)?;
                Ok(Self {
                    parameter_types: plan.parameter_types.clone(),
                    columns: plan.describe(),
                    plan: Plan::Mutation(plan),
                })
            }
            Statement::InsertSelect(..) => Err(SqlError::new(
                "0A000",
                "prepared INSERT SELECT with a source is not supported",
            )),
            Statement::Insert(name, columns, inputs, returning, conflict, queries) => {
                if conflict.is_some() {
                    return Err(SqlError::new(
                        "0A000",
                        "prepared ON CONFLICT is not supported",
                    ));
                }
                let plan = engine::prepare_insert_values(
                    name,
                    columns,
                    inputs,
                    queries,
                    catalog,
                    Some(initial),
                    binding,
                )?
                .with_returning(&returning)?;
                Ok(Self {
                    parameter_types: plan.parameter_types().to_vec(),
                    columns: plan.describe(),
                    plan: Plan::Insert(plan),
                })
            }
            utility => Self::utility(utility, initial),
        }
    }

    pub(super) fn utility(statement: Statement, initial: &[Type]) -> Result<Self, SqlError> {
        if initial.len() > parameters::MAX_PARAMETERS {
            return Err(SqlError::new("54000", "parameter count limit exceeded"));
        }
        if let Some(index) = initial.iter().position(|ty| *ty == Type::Unknown) {
            return Err(SqlError::new(
                "42P18",
                format!("could not determine data type of parameter ${}", index + 1),
            ));
        }
        let utility = engine::prepare_utility(statement)?;
        Ok(Self {
            parameter_types: initial.to_vec(),
            columns: utility.describe(),
            plan: Plan::Utility(utility.into_statement()),
        })
    }

    pub(super) fn execute_select(
        &self,
        catalog: &Catalog,
        values: &[Value],
        context: super::EvaluationContext,
    ) -> Result<Output, SqlError> {
        let (output, failure) = self.execute_select_partial(catalog, values, context)?;
        match failure {
            Some(error) => Err(error),
            None => Ok(output),
        }
    }

    pub(super) fn execute_select_partial(
        &self,
        catalog: &Catalog,
        values: &[Value],
        context: super::EvaluationContext,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        if let Plan::Select {
            regclass_targets, ..
        } = &self.plan
        {
            let names = catalog.relation_names();
            super::regclass::validate_targets(
                regclass_targets,
                context.relations.unwrap_or(&names),
            )?;
        }
        let mut plan = self.rebind_select(catalog)?;
        plan.fold_cases()?;
        Ok(plan.execute_partial(values, context))
    }

    pub(super) fn revalidate(&self, catalog: &Catalog) -> Result<(), SqlError> {
        match &self.plan {
            Plan::Select {
                regclass_targets, ..
            } => {
                super::regclass::validate_targets(regclass_targets, &catalog.relation_names())?;
                self.rebind_select(catalog).map(|_| ())
            }
            Plan::Mutation(plan) => plan.validate_schema(catalog),
            Plan::Insert(plan) => plan.validate_schema(catalog),
            Plan::SequenceCall(call) => call.validate(catalog),
            Plan::Utility(_) | Plan::SessionCall(_) => Ok(()),
        }
    }

    pub(super) fn rebind_select<'a>(
        &self,
        catalog: &'a Catalog,
    ) -> Result<engine::PreparedSelect<'a>, SqlError> {
        let Plan::Select {
            syntax,
            initial_types,
            binding,
            ..
        } = &self.plan
        else {
            return Err(SqlError::new("XX000", "prepared statement is not a SELECT"));
        };
        // Replay analysis with the original declarations, preserving unknown-parameter
        // occurrence ordering. A fixed-type rebind would change that analysis.
        let bound = engine::prepare_select_with_inferred_parameters_with_context(
            syntax.clone(),
            catalog,
            initial_types,
            *binding,
        )?;
        let columns = bound.describe();
        if bound.parameter_types() != self.parameter_types
            || columns.len() != self.columns.len()
            || columns
                .iter()
                .zip(&self.columns)
                .any(|(a, b)| a.name != b.name || a.ty != b.ty || a.qualifier != b.qualifier)
        {
            return Err(SqlError::new(
                "0A000",
                "cached plan must not change result type",
            ));
        }
        Ok(bound)
    }
}
