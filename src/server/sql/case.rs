use super::bind::{self, Bound, Kind};
use super::types::*;

pub fn condition(expr: Bound, position: usize) -> Result<Bound> {
    if ![Type::Bool, Type::Unknown].contains(&expr.ty) {
        return Err(SqlError::new(
            "42804",
            format!(
                "argument of CASE/WHEN must be type boolean, not type {}",
                expr.ty.display_name()
            ),
        )
        .at(position));
    }
    bind::coerce(expr, Type::Bool).map_err(|error| error.at(position))
}

pub fn bind(
    conditions: Vec<Bound>,
    mut results: Vec<Bound>,
    mut positions: Vec<usize>,
    fallback: Bound,
    fallback_position: usize,
    label: String,
    context: BindingContext,
) -> Result<Bound> {
    // PostgreSQL transforms WHEN branches first but chooses result type ELSE-first.
    results.insert(0, fallback);
    positions.insert(0, fallback_position);
    let (ty, results) = bind::common_type(results, &positions, "CASE", context)?;
    let mut results = results.into_iter();
    let fallback = results.next().expect("CASE always has a default result");
    Ok(Bound {
        kind: Kind::Case(
            conditions.into_iter().zip(results).collect(),
            Box::new(fallback),
        ),
        ty,
        label,
    })
}

pub fn evaluate(
    branches: &[(Bound, Bound)],
    fallback: &Bound,
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    for (condition, result) in branches {
        if bind::evaluate(condition, row, parameters, context)? == Value::Bool(true) {
            return bind::evaluate(result, row, parameters, context);
        }
    }
    bind::evaluate(fallback, row, parameters, context)
}
