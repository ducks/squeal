use super::bind::{self, Bound, Kind};
use super::types::*;

pub fn condition(
    test: Option<&Bound>,
    expr: Bound,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    if let Some(test) = test {
        let ty = super::in_list::comparison_type(test.ty, expr.ty, false, position)?;
        if is_timezone_comparison(test.ty, expr.ty) {
            return Ok(expr);
        }
        return bind::coerce_with_context(expr, ty, context).map_err(|error| error.at(position));
    }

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
    (fallback, fallback_position): (Bound, usize),
    test: Option<Bound>,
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
            test.map(Box::new),
        ),
        ty,
        label,
    })
}

pub fn evaluate(
    test: Option<&Bound>,
    branches: &[(Bound, Bound)],
    fallback: &Bound,
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let operand = test
        .map(|test| bind::evaluate(test, row, parameters, context).map(|value| (value, test.ty)))
        .transpose()?;
    for (condition, result) in branches {
        let right = bind::evaluate(condition, row, parameters, context)?;
        let matched = if let Some((value, ty)) = &operand {
            // Each WHEN can choose a different equality operator.
            let cast;
            let (left, left_type) =
                if *ty == condition.ty || is_timezone_comparison(*ty, condition.ty) {
                    (value, *ty)
                } else {
                    cast = cast_context(value.clone(), *ty, condition.ty, false, context)?;
                    (&cast, condition.ty)
                };
            if let Some(result) =
                super::routines::domain_equality(left, left_type, &right, condition.ty, context)?
            {
                result == Value::Bool(true)
            } else {
                compare_values(left, left_type, &right, condition.ty, context)?
                    .is_some_and(|ordering| ordering.is_eq())
            }
        } else {
            right == Value::Bool(true)
        };
        if matched {
            return bind::evaluate(result, row, parameters, context);
        }
    }
    bind::evaluate(fallback, row, parameters, context)
}
