use super::*;
use crate::sql::parser::{Expr, ExprKind};

#[derive(PartialEq)]
enum Operation {
    Count,
    BoolOr,
    JsonAgg,
    Sum(Type),
    Min(Type),
    Max(Type),
}

pub(super) struct Plan {
    pub(super) argument: Option<Bound>,
    operation: Operation,
}

impl Plan {
    pub(super) fn counts_rows(&self) -> bool {
        self.operation == Operation::Count && self.argument.is_none()
    }
}

pub(super) fn bind_aggregate(
    expr: &Expr,
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    context: BindingContext,
    plans: &mut Vec<Plan>,
) -> Result<Option<Bound>> {
    let boolean = |kind| {
        Some(Bound {
            kind,
            ty: Type::Bool,
            label: "?column?".into(),
        })
    };
    if let ExprKind::Not(inner) | ExprKind::Is(inner, ..) = &expr.kind {
        let Some(input) = bind_aggregate(inner, columns, aliases, context, plans)? else {
            return Ok(None);
        };
        let kind = if let ExprKind::Is(_, value, negate, null_test) = &expr.kind {
            Kind::Is(
                Box::new(if *null_test {
                    input
                } else {
                    bind::boolean_expr(input)?
                }),
                *value,
                *negate,
            )
        } else {
            Kind::Not(Box::new(bind::boolean_expr(input)?))
        };
        return Ok(boolean(kind));
    }
    if let ExprKind::Binary(op, left, right) = &expr.kind {
        if !matches!(
            op.as_str(),
            "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=" | "and" | "or"
        ) {
            return Ok(None);
        }
        let a = bind_aggregate(left, columns, aliases, context, plans)?;
        let b = bind_aggregate(right, columns, aliases, context, plans)?;
        if a.is_none() && b.is_none() {
            return Ok(None);
        }
        let operand = |bound: Option<Bound>, input| match bound {
            Some(total) => Ok(total),
            None => bind::bind_with_aliases(input, columns, aliases, context),
        };
        let a = operand(a, left)?;
        let b = operand(b, right)?;
        if matches!(op.as_str(), "and" | "or") {
            return Ok(boolean(Kind::Binary(
                op.clone(),
                Box::new(bind::boolean_expr(a)?),
                Box::new(bind::boolean_expr(b)?),
            )));
        }
        return bind::comparison(op, a, b, expr.position, context).map(Some);
    }
    if let ExprKind::MinMax(_, args) | ExprKind::Coalesce(args) = &expr.kind {
        if !args.iter().any(|e| matches!(&e.kind,ExprKind::Call(name,_) if matches!(name.as_str(),"min"|"max"|"sum"|"count"|"bool_or"))) {
            return Ok(None);
        }
        let mut inputs = Vec::new();
        for arg in args {
            inputs.push(
                match bind_aggregate(arg, columns, aliases, context, plans)? {
                    Some(total) => total,
                    None => bind::bind_with_aliases(arg, columns, aliases, context)?,
                },
            );
        }
        let positions = args.iter().map(|e| e.position).collect::<Vec<_>>();
        if let ExprKind::MinMax(greatest, _) = expr.kind {
            return super::super::minmax::bind(greatest, inputs, &positions, context).map(Some);
        }
        let (ty, args) = bind::common_type(inputs, &positions, "COALESCE", context)?;
        return Ok(Some(Bound {
            kind: Kind::Coalesce(args),
            ty,
            label: "coalesce".into(),
        }));
    }
    let ExprKind::Call(name, args) = &expr.kind else {
        return Ok(None);
    };
    let bind_arg = |arg| bind::bind_with_aliases(arg, columns, aliases, context);
    let (operation, argument) = match (name.as_str(), args.as_slice()) {
        ("count", []) => (Operation::Count, None),
        ("count", [arg]) => (Operation::Count, Some(bind_arg(arg)?)),
        ("json_agg", [arg]) => {
            let value = bind_arg(arg)?;
            super::super::json::check_value(value.ty)?;
            (Operation::JsonAgg, Some(value))
        }
        ("bool_or", [arg]) => {
            let value = bind_arg(arg)?;
            if !matches!(value.ty, Type::Bool | Type::Unknown) {
                return Err(
                    SqlError::new("42883", "bool_or requires a boolean argument").at(expr.position),
                );
            }
            (Operation::BoolOr, Some(bind::boolean_expr(value)?))
        }
        ("min" | "max", [arg]) => {
            let argument = bind_arg(arg)?;
            let ty = argument.ty.domain_base().base_type();
            if !matches!(
                ty,
                Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Float4
                    | Type::Float8
                    | Type::Timestamp(_)
                    | crate::sql::tid::TYPE
                    | Type::Enum(_)
                    | Type::PgLsn
                    | Type::Timestamptz(_)
            ) {
                return Err(SqlError::new(
                    "0A000",
                    "only integer, floating point, enum, TID, pg_lsn and timestamp MIN and MAX inputs are supported",
                )
                .at(expr.position));
            }
            let operation = if name == "min" {
                Operation::Min(ty)
            } else {
                Operation::Max(ty)
            };
            (operation, Some(argument))
        }
        ("sum", [arg]) => {
            let argument = bind_arg(arg)?;
            let output = match argument.ty.domain_base() {
                Type::Int2 | Type::Int4 => Type::Int8,
                Type::Int8 => Type::Numeric,
                Type::Unknown => {
                    return Err(
                        SqlError::new("42725", "function sum(unknown) is not unique")
                            .at(expr.position),
                    );
                }
                ty if ty.is_numeric() || matches!(ty, Type::Float4 | Type::Float8) => {
                    return Err(
                        SqlError::new("0A000", "only integer SUM inputs are supported")
                            .at(expr.position),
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
            (Operation::Sum(output), Some(argument))
        }
        ("sum" | "count" | "bool_or" | "min" | "max", _) => {
            return Err(
                SqlError::new("42883", format!("{name} requires one argument")).at(expr.position),
            );
        }
        _ => return Ok(None),
    };
    let output = match operation {
        Operation::Count => Type::Int8,
        Operation::BoolOr => Type::Bool,
        Operation::JsonAgg => Type::Json,
        Operation::Sum(ty) | Operation::Min(ty) | Operation::Max(ty) => ty,
    };
    let index = if let Some(index) = plans.iter().position(|p| {
        p.operation == operation
            && p.argument == argument
            && !argument.as_ref().is_some_and(bind::volatile)
    }) {
        index
    } else {
        if plans.len() >= 128 {
            return Err(limit("aggregate column limit exceeded"));
        }
        plans.push(Plan {
            argument,
            operation,
        });
        plans.len() - 1
    };
    Ok(Some(Bound {
        kind: Kind::Column(columns.len() + index),
        ty: output,
        label: name.clone(),
    }))
}

#[derive(Default)]
pub(super) struct State {
    totals: Vec<Option<i128>>,
    extrema: BTreeMap<usize, Value>,
    json: BTreeMap<usize, String>,
}

impl State {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of_val(self.totals.as_slice())
            + self.extrema.len() * (std::mem::size_of::<Value>() + 64)
            + self.json.values().map(|s| s.capacity() + 64).sum::<usize>()
    }

    pub(super) fn accumulate(
        &mut self,
        plans: &[Plan],
        row: &[Value],
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<()> {
        self.totals.resize(plans.len(), None);
        for (index, (total, plan)) in self.totals.iter_mut().zip(plans).enumerate() {
            let value = plan
                .argument
                .as_ref()
                .map(|arg| bind::evaluate(arg, row, parameters, context))
                .transpose()?;
            match (&plan.operation, value) {
                (Operation::JsonAgg, Some(value)) => {
                    let output = self.json.entry(index).or_default();
                    output.push_str(if output.is_empty() { "[" } else { ", " });
                    super::super::json::append(output, value)?;
                }
                (_, Some(Value::Null)) => {}
                (
                    op @ (Operation::Min(_) | Operation::Max(_)),
                    Some(
                        n @ (Value::Enum(_)
                        | Value::PgLsn(_)
                        | Value::Tid(..)
                        | Value::Float4(_)
                        | Value::Float8(_)),
                    ),
                ) => {
                    let best = self.extrema.entry(index).or_insert_with(|| n.clone());
                    // The PostgreSQL transition functions keep the newer value on ties.
                    let replace = match op {
                        Operation::Min(_) => n <= *best,
                        _ => n >= *best,
                    };
                    if replace {
                        *best = n;
                    }
                }
                (Operation::Count, _) => *total = Some(total.unwrap_or(0) + 1),
                (Operation::BoolOr, Some(Value::Bool(value))) => {
                    *total = Some(total.unwrap_or(0) | i128::from(value));
                }
                (
                    Operation::Min(_),
                    Some(Value::Integer(n) | Value::Timestamp(n) | Value::Timestamptz(n)),
                ) => {
                    let n = i128::from(n);
                    *total = Some(total.map_or(n, |previous| previous.min(n)));
                }
                (
                    Operation::Max(_),
                    Some(Value::Integer(n) | Value::Timestamp(n) | Value::Timestamptz(n)),
                ) => {
                    let n = i128::from(n);
                    *total = Some(total.map_or(n, |previous| previous.max(n)));
                }
                (Operation::Sum(_), Some(Value::Integer(n))) => {
                    // A bounded scan of signed 64-bit values fits in 128 bits.
                    *total = Some(total.unwrap_or(0) + i128::from(n));
                }
                _ => return Err(SqlError::new("XX000", "invalid integer aggregate input")),
            }
        }
        Ok(())
    }

    pub(super) fn append(mut self, plans: &[Plan], row: &mut Vec<Value>) -> Result<()> {
        for (i, plan) in plans.iter().enumerate() {
            let value = match self.totals.get(i).copied().flatten() {
                None if plan.operation == Operation::JsonAgg => {
                    if let Some(mut output) = self.json.remove(&i) {
                        output.push(']');
                        super::super::json::validate(&output)?;
                        Value::Json(output)
                    } else {
                        Value::Null
                    }
                }
                None if plan.operation == Operation::Count => Value::Integer(0),
                None => self.extrema.remove(&i).unwrap_or(Value::Null),
                Some(n) if plan.operation == Operation::Sum(Type::Numeric) => {
                    Value::Numeric(crate::sql::numeric::input(&n.to_string())?)
                }
                Some(n) => {
                    let n = i64::try_from(n)
                        .map_err(|_| SqlError::new("22003", "bigint out of range"))?;
                    match plan.operation {
                        Operation::BoolOr => Value::Bool(n != 0),
                        Operation::Min(Type::Timestamp(_)) | Operation::Max(Type::Timestamp(_)) => {
                            Value::Timestamp(n)
                        }
                        Operation::Min(Type::Timestamptz(_))
                        | Operation::Max(Type::Timestamptz(_)) => Value::Timestamptz(n),
                        _ => Value::Integer(n),
                    }
                }
            };
            row.push(value);
        }
        Ok(())
    }
}
