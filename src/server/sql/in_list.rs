use super::bind::{self, Bound, Kind};
use super::types::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub left_type: Type,
    pub literal_left: Option<Value>,
    pub values: Vec<Bound>,
    pub comparison: Option<Bound>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub left: Bound,
    pub groups: Vec<Group>,
    pub negate: bool,
}

pub(super) fn comparison_type(
    left: Type,
    right: Type,
    negate: bool,
    position: usize,
) -> Result<Type> {
    if [left, right].contains(&super::geometry::spatial::POINT) {
        let op = if negate { "<>" } else { "=" };
        return Err(SqlError::new(
            "42883",
            format!("operator does not exist: {} {op} {}", left.display_name(), right.display_name()),
        ).at(position)
            .hint("No operator matches the given name and argument types. You might need to add explicit type casts."));
    }
    for ty in [left, right] {
        if ty != Type::Scalar(super::discovery::Kind::OidVector) {
            super::array_cast::require_concrete(ty)?;
        }
    }
    super::json::no_operator(left, right, if negate { "<>" } else { "=" }, position)?;
    if left == Type::PgNodeTree || right == Type::PgNodeTree {
        return Err(SqlError::new(
            "42883",
            "operator does not exist for pg_node_tree",
        ));
    }
    if left == Type::Cstring || right == Type::Cstring {
        return Err(SqlError::new("42883", "operator does not exist for cstring").at(position));
    }
    match (left.string_cast_type(), right.string_cast_type()) {
        (Type::Regtype, Type::Oid) | (Type::Oid, Type::Regtype) => Ok(Type::Oid),
        (Type::Regclass, Type::Regclass | Type::Oid | Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Oid | Type::Int2 | Type::Int4 | Type::Int8, Type::Regclass) => Ok(Type::Oid),
        (Type::Regproc, Type::Regproc | Type::Oid | Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown)
        | (Type::Oid | Type::Int2 | Type::Int4 | Type::Int8 | Type::Unknown, Type::Regproc) => Ok(Type::Oid),
        (Type::Timestamp(_), Type::Timestamp(_)) => Ok(Type::Timestamp(None)),
        (Type::Halfvec(a), Type::Halfvec(b)) if a.oid == b.oid => Ok(Type::Halfvec(a.with_dimensions(None))),
        (Type::Vector(a), Type::Vector(b)) if a.oid == b.oid => Ok(Type::Vector(a.with_dimensions(None))),
        (Type::Timestamptz(_), Type::Timestamptz(_))
        | (Type::Timestamp(_) | Type::Date, Type::Timestamptz(_))
        | (Type::Timestamptz(_), Type::Timestamp(_) | Type::Date) => Ok(Type::Timestamptz(None)),
        (Type::Array(a), Type::Array(b)) if a.base() == b.base() => Ok(Type::Array(a.base())),
        (Type::Float4, Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8)
        | (Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8, Type::Float4) => Ok(Type::Float8),
        (Type::Float8, Type::Float4 | Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8) | (Type::Float4 | Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8, Type::Float8) => Ok(Type::Float8),
        (Type::Numeric, Type::Int2 | Type::Int4 | Type::Int8) | (Type::Int2 | Type::Int4 | Type::Int8, Type::Numeric) => Ok(Type::Numeric),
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
    context: BindingContext,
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
    let operator_type = if array {
        comparison_type(target, target, negate, position)?
    } else {
        target
    };
    let mut groups = Vec::new();
    let mut remaining = Vec::new();
    let mut values = Vec::new();
    for (arg, arg_position, variable) in args {
        if array && !variable {
            // PostgreSQL types array elements before resolving the operator.
            // Regproc names enter as regproc, then compare through oid equality.
            let element =
                bind::coerce_with_context(arg, target, context).map_err(|e| e.at(arg_position))?;
            values.push(
                bind::coerce_with_context(element, operator_type, context)
                    .map_err(|e| e.at(arg_position))?,
            );
        } else {
            remaining.push((arg, arg_position));
        }
    }
    let mut inferred_type = None;
    if array {
        let left_type = if is_timezone_comparison(left.ty, operator_type) {
            left.ty
        } else {
            operator_type
        };
        let coerced_left = bind::coerce_with_context(left.clone(), left_type, context)
            .map_err(|e| e.at(left_position))?;
        let literal_left = parsed_timezone_literal(&left, &coerced_left);
        // The scalar-array path coerces the original Param node. The fallback
        // comparisons coerce copies, so only this path affects later groups.
        if matches!(left.kind, Kind::InferredParameter(_)) && left.ty == Type::Unknown {
            left.ty = operator_type;
        }
        inferred_type = Some(operator_type);
        groups.push(Group {
            left_type,
            literal_left,
            comparison: None,
            values,
        });
    }
    for (arg, arg_position) in remaining {
        let target = comparison_type(left.ty, arg.ty, negate, position)?;
        let mixed = is_timezone_comparison(left.ty, arg.ty);
        let left_type = if mixed { left.ty } else { target };
        let right_type = if mixed { arg.ty } else { target };
        let coerced_left = bind::coerce_with_context(left.clone(), left_type, context)
            .map_err(|e| e.at(left_position))?;
        let literal_left = parsed_timezone_literal(&left, &coerced_left);
        inferred_type = Some(target);
        groups.push(Group {
            left_type,
            literal_left,
            comparison: None,
            values: vec![
                bind::coerce_with_context(arg, right_type, context)
                    .map_err(|e| e.at(arg_position))?,
            ],
        });
    }
    if matches!(left.kind, Kind::InferredParameter(_)) && left.ty == Type::Unknown {
        left.ty = inferred_type.expect("nonempty IN list");
    }
    for group in &mut groups {
        let ty = group.left_type;
        if matches!(ty, Type::Base(_)) {
            let operand = |i| Bound {
                ty,
                kind: Kind::Column(i),
                label: "?column?".into(),
            };
            let comparison = super::operator::base_comparison(
                if negate { "<>" } else { "=" },
                operand(0),
                operand(1),
                context,
                position,
            )?;
            if comparison.ty != Type::Bool {
                return Err(
                    SqlError::new("42804", "IN comparison must return boolean").at(position)
                );
            }
            group.comparison = Some(comparison);
        }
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

fn parsed_timezone_literal(original: &Bound, coerced: &Bound) -> Option<Value> {
    if original.ty == Type::Unknown
        && matches!(original.kind, Kind::Literal(_))
        && matches!(coerced.ty, Type::Timestamptz(_))
    {
        if let Kind::Literal(value) = &coerced.kind {
            return Some(value.clone());
        }
    }
    None
}

pub fn evaluate(
    plan: &Plan,
    row: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Value> {
    let mut null = false;
    for group in &plan.groups {
        let left = if let Some(value) = &group.literal_left {
            value.clone()
        } else {
            cast_context(
                bind::evaluate(&plan.left, row, parameters, context)?,
                plan.left.ty,
                group.left_type,
                false,
                context,
            )?
        };
        // PostgreSQL evaluates every array element before testing membership.
        // Column-containing items are separate comparisons and can short-circuit.
        if let Some(comparison) = &group.comparison {
            // A non-strict comparison must see both operands even when either
            // is NULL. NOT IN uses the inequality function and folds with AND.
            let values = group
                .values
                .iter()
                .map(|v| bind::evaluate(v, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            let mut pair = [left, Value::Null];
            for value in values {
                pair[1] = value;
                match bind::evaluate(comparison, &pair, &[], context)? {
                    Value::Bool(v) if v != plan.negate => return Ok(Value::Bool(v)),
                    Value::Null => null = true,
                    Value::Bool(_) => {}
                    _ => return Err(SqlError::new("XX000", "invalid IN comparison result")),
                }
            }
            continue;
        }
        let mut matched = false;
        for value in &group.values {
            let right_type = value.ty;
            let value = bind::evaluate(value, row, parameters, context)?;
            match compare_values(&left, group.left_type, &value, right_type, context)? {
                None => null = true,
                Some(ordering) if ordering.is_eq() => matched = true,
                Some(_) => {}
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
