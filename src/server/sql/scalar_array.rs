use super::bind::{self, Bound, Column, Kind};
use super::discovery;
use super::parser::{Expr, ExprKind};
use super::types::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub left: Bound,
    pub array: Bound,
    pub comparison: Bound,
    pub all: bool,
}

pub fn bind(
    mut left: Bound,
    mut array: Bound,
    operator: &str,
    all: bool,
    position: usize,
    context: BindingContext,
) -> Result<Bound> {
    if array.ty == Type::Unknown {
        let scalar = if left.ty == Type::Unknown {
            Type::Text
        } else {
            left.ty.base_type()
        };
        let element = super::array::Element::from_type(scalar).ok_or_else(|| {
            SqlError::new("0A000", "array element type is not supported").at(position)
        })?;
        array = bind::coerce_with_context(array, Type::Array(element), context)?;
    }
    let element = match array.ty {
        Type::Array(element) => element,
        ty => discovery::vector_element(ty).ok_or_else(|| {
            SqlError::new("42809", "op ANY/ALL (array) requires array on right side").at(position)
        })?,
    };
    if left.ty == Type::Unknown {
        left = bind::coerce_with_context(left, element.ty(), context)?;
    }
    let column = |name: &str| Expr {
        position,
        kind: ExprKind::Column(None, name.into()),
    };
    let comparison = bind::bind_with_context(
        &Expr {
            position,
            kind: ExprKind::Binary(
                operator.into(),
                Box::new(column("scalar")),
                Box::new(column("element")),
            ),
        },
        &[
            Column {
                qualifier: None,
                name: "scalar".into(),
                ty: left.ty,
            },
            Column {
                qualifier: None,
                name: "element".into(),
                ty: element.ty(),
            },
        ],
        context,
    )?;
    Ok(Bound {
        kind: Kind::ScalarArray(Box::new(Plan {
            left,
            array,
            comparison,
            all,
        })),
        ty: Type::Bool,
        label: "?column?".into(),
    })
}

pub fn evaluate(
    plan: &Plan,
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let left = bind::evaluate(&plan.left, row, parameters, context)?;
    let array = bind::evaluate(&plan.array, row, parameters, context)?;
    let values = match array {
        Value::Null => return Ok(Value::Null),
        Value::Array(array) => array.values,
        Value::Scalar(_, text) if discovery::vector_element(plan.array.ty).is_some() => {
            discovery::vector_values(&text)?
        }
        _ => return Err(SqlError::new("XX000", "invalid scalar-array operand")),
    };
    if values.is_empty() {
        return Ok(Value::Bool(plan.all));
    }
    if left == Value::Null {
        return Ok(Value::Null);
    }
    let mut saw_null = false;
    let mut operands = [left, Value::Null];
    for value in values {
        operands[1] = value;
        let result = bind::evaluate(&plan.comparison, &operands, &[], context)?;
        match result {
            Value::Bool(value) if value != plan.all => return Ok(Value::Bool(value)),
            Value::Bool(_) => {}
            Value::Null => saw_null = true,
            _ => return Err(SqlError::new("XX000", "nonboolean scalar-array comparison")),
        }
    }
    Ok(if saw_null {
        Value::Null
    } else {
        Value::Bool(plan.all)
    })
}
