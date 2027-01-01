use super::*;
use crate::sql::{
    array::{self, Array, Dimension, Element},
    parser::InsertStep,
    record,
};

#[derive(Clone)]
pub(super) enum Step {
    Field(usize, Vec<Type>),
    Index(Element, Box<Bound>),
}

pub(super) fn bind_path(
    column: &mut InsertColumn,
    mut ty: Type,
    catalog: &Catalog,
    binding: BindingContext,
    initial: &[Type],
    inference: Option<&std::sync::Arc<inference::Context>>,
    targets: &mut Vec<u32>,
) -> Result<(Type, Vec<Step>)> {
    let mut steps = Vec::new();
    let position = column.position.unwrap_or(1);
    let mut target_name = column.name.as_str();
    for part in &mut column.path {
        ty = ty.domain_base();
        match part {
            InsertStep::Field(name) => {
                let Type::Composite(id) = ty else {
                    return Err(SqlError::new(
                        "42804",
                        format!(r#"cannot assign to field "{name}" of column "{target_name}" because its type {} is not a composite type"#,ty.display_name()),
                    ).at(position));
                };
                let desc = catalog
                    .enum_types()
                    .base
                    .composites
                    .get(&id)
                    .ok_or_else(|| SqlError::new("42704", "unknown composite type"))?;
                let i = desc
                    .iter()
                    .position(|(field, _)| field == name)
                    .ok_or_else(|| {
                        SqlError::new("42703",format!(r#"cannot assign to field "{name}" of column "{target_name}" because there is no such column in data type {}"#,crate::sql::base::name(ty,catalog.enum_types()))).at(position)
                    })?;
                target_name = name;
                ty = desc[i].1;
                steps.push(Step::Field(i, desc.iter().map(|f| f.1).collect()));
            }
            InsertStep::Index(expr) => {
                if matches!(steps.last(), Some(Step::Index(..))) {
                    return Err(SqlError::new(
                        "0A000",
                        "multidimensional INSERT targets are not supported",
                    )
                    .at(position));
                }
                let Type::Array(element) = ty else {
                    return Err(SqlError::new(
                        "42804",
                        format!(
                            "cannot subscript type {} because it does not support subscripting",
                            ty.display_name()
                        ),
                    ));
                };
                crate::sql::regclass::resolve_expr_collect(
                    expr,
                    &catalog.relation_names(),
                    targets,
                    binding.search_path,
                )?;
                if let Some(context) = inference {
                    inference::annotate(expr, context, 0)?;
                } else {
                    parameters::resolve_expr(expr, initial, 0)?;
                }
                let bound = bind::bind_with_context(expr, &[], binding)?;
                if !matches!(bound.ty, Type::Int2 | Type::Int4 | Type::Unknown) {
                    return Err(
                        SqlError::new("42804", "array subscript must have type integer")
                            .at(expr.position),
                    );
                }
                let index = bind::coerce_with_context(bound, Type::Int4, binding)?;
                steps.push(Step::Index(element, Box::new(index)));
                ty = element.ty();
            }
        }
    }
    Ok((ty, steps))
}

pub(super) fn assign(
    target: &mut Value,
    path: &[Step],
    value: Value,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<()> {
    let Some((step, rest)) = path.split_first() else {
        *target = value;
        return Ok(());
    };
    match step {
        Step::Field(index, types) => {
            let mut fields = match std::mem::replace(target, Value::Null) {
                Value::Null => types.iter().map(|ty| (*ty, Value::Null)).collect(),
                Value::Record(r) => r.into_fields(),
                _ => return Err(SqlError::new("42804", "expected a composite value")),
            };
            let field = fields
                .get_mut(*index)
                .ok_or_else(|| SqlError::new("42804", "invalid composite descriptor"))?;
            assign(&mut field.1, rest, value, parameters, context)?;
            *target = record::build(fields.into_iter().map(Ok), context)?;
        }
        Step::Index(element, expr) => {
            let Value::Integer(n) = bind::evaluate(expr, &[], parameters, context)? else {
                return Err(SqlError::new(
                    "22004",
                    "array subscript in assignment must not be null",
                ));
            };
            let index =
                i32::try_from(n).map_err(|_| SqlError::new("22003", "integer out of range"))?;
            if *target == Value::Null {
                *target = Value::Array(Box::new(Array {
                    element: *element,
                    dimensions: vec![],
                    values: vec![],
                }));
            }
            let Value::Array(a) = target else {
                return Err(SqlError::new("42804", "expected an array value"));
            };
            let (lower, upper) = match a.dimensions.as_slice() {
                [] => (index, n),
                [d] => (
                    d.lower.min(index),
                    n.max(i64::from(d.lower) + d.length as i64 - 1),
                ),
                _ => return Err(SqlError::new("2202E", "wrong number of array subscripts")),
            };
            let length = usize::try_from(upper - i64::from(lower) + 1)
                .ok()
                .filter(|len| *len <= array::MAX_ELEMENTS && upper < i64::from(i32::MAX))
                .ok_or_else(|| limit("array assignment exceeds bounds"))?;
            let shift = a
                .dimensions
                .first()
                .map_or(0, |d| (d.lower - lower) as usize);
            a.values.resize(length, Value::Null);
            a.values.rotate_right(shift);
            a.dimensions = vec![Dimension { length, lower }];
            let item = &mut a.values[(index - lower) as usize];
            assign(item, rest, value, parameters, context)?;
            // Every array element replacement coerces its own domain, even
            // when another assignment will touch the same subscript later.
            if let Element::Domain(domain) = element {
                domain.check(item)?;
                domain.check_registered(item, context.enums)?;
            }
            if !array::valid(a, *element) {
                return Err(limit("invalid or oversized array assignment"));
            }
        }
    }
    Ok(())
}
