use super::*;
use crate::sql::parser::{Expr, ExprKind};

pub(super) struct Plan {
    pub(super) argument: Bound,
    output: Type,
}

pub(super) fn bind_sum(
    expr: &Expr,
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    context: BindingContext,
    plans: &mut Vec<Plan>,
) -> Result<Option<Bound>> {
    let ExprKind::Call(name, args) = &expr.kind else {
        return Ok(None);
    };
    if name != "sum" {
        return Ok(None);
    }
    let [arg] = args.as_slice() else {
        return Err(SqlError::new("42883", "sum requires one argument").at(expr.position));
    };
    let argument = bind::bind_with_aliases(arg, columns, aliases, context)?;
    let output = match argument.ty.domain_base() {
        Type::Int2 | Type::Int4 => Type::Int8,
        Type::Int8 => Type::Numeric,
        Type::Unknown => {
            return Err(
                SqlError::new("42725", "function sum(unknown) is not unique").at(expr.position),
            );
        }
        ty if ty.is_numeric() || matches!(ty, Type::Float4 | Type::Float8) => {
            return Err(
                SqlError::new("0A000", "only integer SUM inputs are supported").at(expr.position),
            );
        }
        ty => {
            return Err(SqlError::new(
                "42883",
                format!("function sum({}) does not exist", ty.display_name()),
            )
            .at(expr.position));
        }
    };
    let index = if let Some(index) = plans
        .iter()
        .position(|p| p.argument == argument && !bind::volatile(&argument))
    {
        index
    } else {
        if plans.len() >= 128 {
            return Err(limit("aggregate column limit exceeded"));
        }
        plans.push(Plan { argument, output });
        plans.len() - 1
    };
    Ok(Some(Bound {
        kind: Kind::Column(columns.len() + index),
        ty: output,
        label: "sum".into(),
    }))
}

pub(super) fn validate(
    projections: &[Bound],
    order: &[(crate::sql::order::Key, bool)],
    columns: &[Column],
) -> Result<()> {
    let mut used = BTreeSet::new();
    for projection in projections {
        view_projection::referenced_columns(projection, &mut used);
    }
    for (key, _) in order {
        if let crate::sql::order::Key::Expression(expr) = key {
            view_projection::referenced_columns(expr, &mut used);
        }
    }
    if let Some(column) = used.first().and_then(|i| columns.get(*i)) {
        return Err(SqlError::new(
            "42803",
            format!(
                "column \"{}\" must appear in the GROUP BY clause or be used in an aggregate function",
                column.name
            ),
        ));
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct State {
    totals: Vec<Option<i128>>,
}

impl State {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of_val(self.totals.as_slice())
    }

    pub(super) fn accumulate(
        &mut self,
        plans: &[Plan],
        row: &[Value],
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<()> {
        self.totals.resize(plans.len(), None);
        for (total, plan) in self.totals.iter_mut().zip(plans) {
            match bind::evaluate(&plan.argument, row, parameters, context)? {
                Value::Null => {}
                Value::Integer(n) => {
                    // A bounded scan of signed 64-bit values fits in 128 bits.
                    *total = Some(total.unwrap_or(0) + i128::from(n));
                }
                _ => return Err(SqlError::new("XX000", "invalid integer SUM input")),
            }
        }
        Ok(())
    }

    pub(super) fn append(self, plans: &[Plan], row: &mut Vec<Value>) -> Result<()> {
        for (i, plan) in plans.iter().enumerate() {
            let value = match self.totals.get(i).copied().flatten() {
                None => Value::Null,
                Some(n) if plan.output == Type::Numeric => {
                    Value::Numeric(crate::sql::numeric::input(&n.to_string())?)
                }
                Some(n) => Value::Integer(
                    i64::try_from(n).map_err(|_| SqlError::new("22003", "bigint out of range"))?,
                ),
            };
            row.push(value);
        }
        Ok(())
    }
}

pub(super) fn scan(
    select: &PreparedSelect<'_>,
    parameters: &[Value],
    context: EvaluationContext,
    visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
) -> Result<()> {
    let mut state = State::default();
    view_execution::scan(&select.plans, parameters, context, &mut |row| {
        if let Some(filter) = &select.filter {
            if bind::evaluate(filter, row, parameters, context)? != Value::Bool(true) {
                return Ok(true);
            }
        }
        state.accumulate(&select.sums, row, parameters, context)?;
        Ok(true)
    })?;
    let width = select.plans.iter().map(|p| p.columns.len()).sum::<usize>();
    if state.bytes() + width * std::mem::size_of::<Value>() > MAX_BYTES {
        return Err(limit("aggregate memory limit exceeded"));
    }
    let mut row = vec![Value::Null; width];
    state.append(&select.sums, &mut row)?;
    visit(&row)?;
    Ok(())
}
