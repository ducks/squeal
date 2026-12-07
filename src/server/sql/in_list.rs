use super::bind::{self, Bound, Kind};
use super::types::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub left_type: Type,
    pub values: Vec<Bound>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub left: Bound,
    pub groups: Vec<Group>,
    pub negate: bool,
}

fn comparison_type(left: Type, right: Type, negate: bool, position: usize) -> Result<Type> {
    super::array_cast::require_concrete(left)?;
    super::array_cast::require_concrete(right)?;
    super::json::no_operator(left, right, if negate { "<>" } else { "=" }, position)?;
    if left == Type::Cstring || right == Type::Cstring {
        return Err(SqlError::new("42883", "operator does not exist for cstring").at(position));
    }
    match (left.string_cast_type(), right.string_cast_type()) {
        (Type::Regclass, Type::Regclass | Type::Oid | Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Oid | Type::Int2 | Type::Int4 | Type::Int8, Type::Regclass) => Ok(Type::Oid),
        (Type::Regproc, Type::Regproc | Type::Oid | Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown)
        | (Type::Oid | Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown, Type::Regproc) => Ok(Type::Oid),
        (Type::Timestamp(_), Type::Timestamp(_)) => Ok(Type::Timestamp(None)),
        (Type::Array(a), Type::Array(b)) if a.base() == b.base() => Ok(Type::Array(a.base())),
        (Type::Float8, Type::Int2 | Type::Int4 | Type::Int8) | (Type::Int2 | Type::Int4 | Type::Int8, Type::Float8) => Ok(Type::Float8),
        (Type::Unknown, Type::Unknown) => Ok(Type::Text),
        (Type::Name, Type::Text) | (Type::Text, Type::Name) => Ok(Type::Text),
        (Type::Char, Type::Text) | (Type::Text, Type::Char) => Ok(Type::Text),
        (Type::Char, Type::Name) | (Type::Name, Type::Char) => Ok(Type::Text),
        (Type::Unknown, t) | (t, Type::Unknown) => Ok(t.base_type()),
        (Type::Int2 | Type::Int4, Type::Int8) | (Type::Int8, Type::Int2 | Type::Int4) => Ok(Type::Int8),
        (Type::Int2, Type::Int4) | (Type::Int4, Type::Int2) => Ok(Type::Int4),
        (Type::Oid, Type::Int2 | Type::Int4 | Type::Int8) | (Type::Int2 | Type::Int4 | Type::Int8, Type::Oid) => Ok(Type::Oid),
        (a, b) if a == b => Ok(a),
        (a, b) => Err(SqlError::new("42883", format!(
            "operator does not exist: {} {} {}", a.display_name(),
            if negate { "<>" } else { "=" }, b.display_name()))
            .at(position)
            .hint("No operator matches the given name and argument types. You might need to add explicit type casts.")),
    }
}

pub fn bind(
    mut left: Bound,
    left_position: usize,
    args: Vec<(Bound, usize, bool)>,
    negate: bool,
    position: usize,
) -> Result<Bound> {
    let mut target = left.ty.base_type();
    let mut compatible = true;
    let constants = args.iter().filter(|(_, _, variable)| !variable).count();
    for (arg, _, _) in args.iter().filter(|(_, _, variable)| !variable) {
        if matches!(
            (target, arg.ty),
            (Type::Char, Type::Text | Type::Name) | (Type::Text | Type::Name, Type::Char)
        ) {
            compatible = false;
        }
        if arg.ty == Type::Unknown {
            continue;
        }
        match (target, arg.ty) {
            (Type::Name, Type::Varchar(_)) | (Type::Varchar(_), Type::Name) => {
                target = Type::Name;
                continue;
            }
            (Type::Varchar(_), Type::Text | Type::Varchar(_)) | (Type::Text, Type::Varchar(_)) => {
                target = target.base_type();
                continue;
            }
            _ => {}
        }
        if matches!(
            (target, arg.ty),
            (Type::Name, Type::Text)
                | (Type::Text, Type::Name)
                | (Type::Regproc, Type::Oid | Type::Regproc)
                | (Type::Oid, Type::Regproc)
        ) {
            continue;
        }
        if matches!(
            (target, arg.ty),
            (Type::Regproc, Type::Int2 | Type::Int4 | Type::Int8)
                | (
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown,
                    Type::Regproc
                )
        ) {
            target = Type::Regproc;
            continue;
        }
        match comparison_type(target, arg.ty, negate, position) {
            Ok(ty) => target = ty,
            Err(_) => compatible = false,
        }
    }
    if target == Type::Unknown {
        target = Type::Text;
    }
    let array = constants > 1 && compatible;
    let operator_type = comparison_type(target, target, negate, position)?;
    let mut groups = Vec::new();
    let mut remaining = Vec::new();
    let mut values = Vec::new();
    for (arg, arg_position, variable) in args {
        if array && !variable {
            // PostgreSQL types array elements before resolving the operator.
            // Regproc names enter as regproc, then compare through oid equality.
            let element = bind::coerce(arg, target).map_err(|e| e.at(arg_position))?;
            values.push(bind::coerce(element, operator_type).map_err(|e| e.at(arg_position))?);
        } else {
            remaining.push((arg, arg_position));
        }
    }
    let mut inferred_type = None;
    if array {
        bind::coerce(left.clone(), operator_type).map_err(|e| e.at(left_position))?;
        // The scalar-array path coerces the original Param node. The fallback
        // comparisons coerce copies, so only this path affects later groups.
        if matches!(left.kind, Kind::InferredParameter(_)) && left.ty == Type::Unknown {
            left.ty = operator_type;
        }
        inferred_type = Some(operator_type);
        groups.push(Group {
            left_type: operator_type,
            values,
        });
    }
    for (arg, arg_position) in remaining {
        let target = comparison_type(left.ty, arg.ty, negate, position)?;
        bind::coerce(left.clone(), target).map_err(|e| e.at(left_position))?;
        inferred_type = Some(target);
        groups.push(Group {
            left_type: target,
            values: vec![bind::coerce(arg, target).map_err(|e| e.at(arg_position))?],
        });
    }
    if matches!(left.kind, Kind::InferredParameter(_)) && left.ty == Type::Unknown {
        left.ty = inferred_type.expect("nonempty IN list");
    }
    Ok(Bound {
        kind: Kind::In(Box::new(Plan {
            left,
            groups,
            negate,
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
    let mut null = false;
    for group in &plan.groups {
        let left = cast(
            bind::evaluate(&plan.left, row, parameters, context)?,
            plan.left.ty,
            group.left_type,
        )?;
        // PostgreSQL evaluates every array element before testing membership.
        // Column-containing items are separate comparisons and can short-circuit.
        let mut matched = false;
        for value in &group.values {
            let value = bind::evaluate(value, row, parameters, context)?;
            if left == Value::Null || value == Value::Null {
                null = true;
            } else if left == value {
                matched = true;
            }
        }
        if matched {
            return Ok(Value::Bool(!plan.negate));
        }
    }
    Ok(if null {
        Value::Null
    } else {
        Value::Bool(plan.negate)
    })
}
