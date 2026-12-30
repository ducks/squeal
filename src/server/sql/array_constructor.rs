use super::array::{Array, Dimension, Element};
use super::bind::{self, Bound, Kind};
use super::parser::{Expr, ExprKind};
use super::types::*;

pub fn set_target(expr: &mut Expr, element: Element) {
    if let ExprKind::Array(args, target) = &mut expr.kind {
        *target = Some(element);
        for arg in args {
            set_target(arg, element);
        }
    }
}

pub fn bind(
    args: Vec<Bound>,
    positions: &[usize],
    target: Option<Element>,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    let nested = args.iter().any(|arg| matches!(arg.ty, Type::Array(_)));
    let (element, args) = if let Some(element) = target {
        let ty = if nested {
            Type::Array(element)
        } else {
            element.ty()
        };
        let args = args
            .into_iter()
            .zip(positions)
            .map(|(arg, &pos)| {
                bind::coerce_mode_with_context(arg, ty, true, context).map_err(|mut e| {
                    e.position.get_or_insert(pos);
                    e
                })
            })
            .collect::<Result<Vec<_>>>()?;
        (element, args)
    } else {
        if args.is_empty() {
            return Err(
                SqlError::new("42P18", "cannot determine type of empty array")
                    .at(position)
                    .hint("Explicitly cast to the desired type, for example ARRAY[]::integer[]."),
            );
        }
        let (ty, args) = bind::common_type(args, positions, "ARRAY", context)?;
        let element = match ty {
            Type::Array(element) if nested => element,
            _ => Element::resolve(ty, context.enums).ok_or_else(|| {
                SqlError::new("0A000", "array element type is not supported").at(position)
            })?,
        };
        (element, args)
    };
    Ok(Bound {
        kind: Kind::ArrayConstructor(element, args, nested),
        ty: Type::Array(element),
        label: "array".into(),
    })
}

pub fn evaluate(
    element: Element,
    args: &[Bound],
    nested: bool,
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let capacity = || SqlError::new("0A000", "array constructor exceeds native resource limits");
    let mismatch = || {
        SqlError::new(
            "2202E",
            "multidimensional arrays must have array expressions with matching dimensions",
        )
    };
    let mut operands = Vec::new();
    let mut bytes = 0usize;
    for arg in args {
        let value = bind::evaluate(arg, row, parameters, context)?;
        bytes = bytes
            .checked_add(value.bytes() + 64)
            .filter(|n| *n <= 32 * 1024 * 1024)
            .ok_or_else(capacity)?;
        operands.push(value);
    }
    let mut result = Array {
        element,
        dimensions: Vec::new(),
        values: Vec::new(),
    };
    if nested {
        let mut empty = false;
        let mut count = 0;
        for operand in operands {
            let array = match operand {
                Value::Null => {
                    empty = true;
                    continue;
                }
                Value::Array(array) => array,
                _ => {
                    return Err(SqlError::new(
                        "XX000",
                        "nonarray nested constructor operand",
                    ));
                }
            };
            if array.values.is_empty() {
                empty = true;
                continue;
            }
            if count == 0 {
                if array.dimensions.len() >= 6 {
                    return Err(SqlError::new(
                        "54000",
                        "number of array dimensions exceeds the maximum allowed (6)",
                    ));
                }
                result.dimensions = array.dimensions;
            } else if result.dimensions != array.dimensions {
                return Err(mismatch());
            }
            count += 1;
            if result.values.len().saturating_add(array.values.len()) > 10_000 {
                return Err(capacity());
            }
            result.values.extend(array.values);
        }
        if count > 0 {
            if empty {
                return Err(mismatch());
            }
            result.dimensions.insert(
                0,
                Dimension {
                    length: count,
                    lower: 1,
                },
            );
        }
    } else {
        if operands.len() > 10_000 {
            return Err(capacity());
        }
        if !operands.is_empty() {
            result.dimensions.push(Dimension {
                length: operands.len(),
                lower: 1,
            });
        }
        result.values = operands;
    }
    if !super::array::valid(&result, element) {
        return Err(capacity());
    }
    Ok(Value::Array(Box::new(result)))
}
