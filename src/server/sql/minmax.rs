use super::bind::{self, Bound, Kind};
use super::types::*;

pub fn bind(
    greatest: bool,
    args: Vec<Bound>,
    positions: &[usize],
    context: BindingContext,
) -> Result<Bound> {
    let name = if greatest { "GREATEST" } else { "LEAST" };
    let (ty, args) = bind::common_type(args, positions, name, context)?;
    super::array_cast::require_concrete(ty)?;
    if matches!(ty, Type::PgNodeTree | Type::Cstring | Type::Json) {
        return Err(SqlError::new(
            "42883",
            format!(
                "could not identify a comparison function for type {}",
                ty.name()
            ),
        ));
    }
    Ok(Bound {
        kind: Kind::MinMax(greatest, args),
        ty,
        label: name.to_ascii_lowercase(),
    })
}

pub fn evaluate(
    greatest: bool,
    args: &[Bound],
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let mut selected = Value::Null;
    for arg in args {
        let value = bind::evaluate(arg, row, parameters, context)?;
        if value == Value::Null {
            continue;
        }
        if selected == Value::Null
            || (greatest && value > selected)
            || (!greatest && value < selected)
        {
            selected = value;
        }
    }
    Ok(selected)
}
