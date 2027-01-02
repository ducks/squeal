use super::*;
use crate::sql::array::{Array, Dimension, Element};
use crate::sql::clock_types::{INTERVAL, IntervalAggregate};
use crate::sql::numeric::aggregate::{Operation as DecimalOp, State as DecimalState};
use crate::sql::parser::{Expr, ExprKind};
use crate::sql::ranges::multirange;

#[derive(PartialEq)]
enum Operation {
    Count,
    DistinctCount,
    Percentile(Type, Option<f64>, usize),
    Rank(Vec<(Bound, Value)>),
    Collect(Element, Option<Box<Bound>>, bool, bool),
    BoolOr,
    BoolAnd,
    RangeUnion(Type),
    RangeIntersection(Type),
    JsonAgg,
    StringAgg(String),
    Average,
    IntervalAverage,
    Decimal(DecimalOp),
    Sum(Type),
    Min(Type),
    Max(Type),
}

pub(super) struct Plan {
    pub(super) argument: Option<Bound>,
    operation: Operation,
    prefix: Option<usize>,
    filter: Option<Bound>,
}

impl Plan {
    pub(super) fn arguments(&mut self) -> impl Iterator<Item = &mut Bound> {
        let (key, keys) = match &mut self.operation {
            Operation::Collect(_, key, ..) => (key.as_deref_mut(), &mut [][..]),
            Operation::Rank(keys) => (None, keys.as_mut_slice()),
            _ => (None, &mut [][..]),
        };
        self.argument
            .iter_mut()
            .chain(keys.iter_mut().map(|(key, _)| key))
            .chain(key)
            .chain(self.filter.iter_mut())
    }

    pub(super) fn integer_sum(&self) -> Option<usize> {
        let Kind::Column(col) = self.argument.as_ref()?.kind else {
            return None;
        };
        (matches!(self.operation, Operation::Sum(Type::Int8)) && self.filter.is_none())
            .then_some(col)
    }

    pub(super) fn decimal(&self) -> bool {
        matches!(
            self.operation,
            Operation::Decimal(_) | Operation::Min(Type::Numeric) | Operation::Max(Type::Numeric)
        )
    }

    pub(super) fn distinct_column(&self) -> Option<usize> {
        let Kind::Column(i) = self.argument.as_ref()?.kind else {
            return None;
        };
        (self.operation == Operation::DistinctCount && self.filter.is_none()).then_some(i)
    }

    pub(super) fn counts_rows(&self) -> bool {
        self.operation == Operation::Count && self.argument.is_none() && self.filter.is_none()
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
            "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=" | "and" | "or" | "+" | "-" | "*" | "||"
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
        if op == "||" {
            if !bind::text_concat_types(a.ty, b.ty) {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported concatenated aggregate types",
                ));
            }
            return bind::text_concat(a, b).map(Some);
        }
        if matches!(op.as_str(), "and" | "or") {
            return Ok(boolean(Kind::Binary(
                op.clone(),
                Box::new(bind::boolean_expr(a)?),
                Box::new(bind::boolean_expr(b)?),
            )));
        }
        if matches!(op.as_str(), "+" | "-" | "*") {
            return bind::arithmetic(op, a, b, expr.position, context).map(Some);
        }
        return bind::comparison(op, a, b, expr.position, context).map(Some);
    }
    if let ExprKind::MinMax(_, args) | ExprKind::Coalesce(args) = &expr.kind {
        let aggregate = |arg: &Expr| match &arg.kind {
            ExprKind::Call(name, _) => matches!(
                name.strip_prefix("\0filtered.").unwrap_or(name),
                "min"
                    | "max"
                    | "sum"
                    | "avg"
                    | "variance"
                    | "var_samp"
                    | "var_pop"
                    | "stddev"
                    | "stddev_samp"
                    | "stddev_pop"
                    | "count"
                    | "bool_or"
                    | "bool_and"
                    | "every"
                    | "range_agg"
                    | "range_intersect_agg"
            ),
            _ => false,
        };
        if !args.iter().any(aggregate) {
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
    if let ExprKind::Cast(arg, ty, ..) = &expr.kind {
        let Some(input) = bind_aggregate(arg, columns, aliases, context, plans)? else {
            return Ok(None);
        };
        return bind::coerce_mode_with_context(input, *ty, true, context).map(Some);
    }
    let ExprKind::Call(name, args) = &expr.kind else {
        return Ok(None);
    };
    let bind_arg = |arg| {
        bind::bind_with_aliases(arg, columns, aliases, context).map_err(|e| {
            if e.code == "42P20" {
                SqlError::new(
                    "42803",
                    "aggregate function calls cannot contain window function calls",
                )
                .at(arg.position)
            } else {
                e
            }
        })
    };
    if let ("\0array_slice", [input, start, end]) = (name.as_str(), args.as_slice()) {
        let previous = plans.len();
        let Some(array) = bind_aggregate(input, columns, aliases, context, plans)? else {
            return Ok(None);
        };
        // Limit only a private array aggregate. A later unsliced reference
        // must not reuse the state of an earlier slice.
        if let Kind::Column(i) = array.kind
            && i >= columns.len() + previous
            && let Some(plan) = plans.get_mut(i - columns.len())
            && matches!(plan.operation, Operation::Collect(_, Some(_), ..))
            && let ExprKind::Literal(Value::Integer(upper), _) = end.kind
            && (1..=5000).contains(&upper)
        {
            plan.prefix = Some(upper as usize);
        }
        return bind::array_slice(
            array,
            [(bind_arg(start)?, start), (bind_arg(end)?, end)],
            expr.position,
        )
        .map(Some);
    }
    let (name, args, filter) = if let Some(aggregate) = name.strip_prefix("\0filtered.") {
        let Some((predicate, args)) = args.split_last() else {
            return Err(SqlError::new("42601", "missing FILTER predicate"));
        };
        let bound = bind_arg(predicate)?;
        if !matches!(bound.ty, Type::Bool | Type::Unknown) {
            return Err(SqlError::new(
                "42804",
                format!(
                    "argument of FILTER must be type boolean, not type {}",
                    bound.ty.display_name()
                ),
            )
            .at(predicate.position));
        }
        (aggregate, args, Some(bind::boolean_expr(bound)?))
    } else {
        (name.as_str(), args.as_slice(), None)
    };
    let (operation, argument) = match (name, args) {
        ("format" | "\0variadic.format" | "array_to_string", args) => {
            let mut totals = Vec::new();
            for arg in args {
                totals.push(bind_aggregate(arg, columns, aliases, context, plans)?);
            }
            if totals.iter().all(Option::is_none) {
                return Ok(None);
            }
            let inputs = totals
                .into_iter()
                .zip(args)
                .map(|(total, arg)| total.map_or_else(|| bind_arg(arg), Ok))
                .collect::<Result<_>>()?;
            return crate::sql::identifiers::bind(
                if name == "array_to_string" {
                    crate::sql::functions::Function::ArrayToString
                } else {
                    crate::sql::functions::Function::Format
                },
                name,
                inputs,
                expr.position,
                args.last().map_or(expr.position, |a| a.position),
            )
            .map(Some);
        }
        ("string_agg", [arg, separator]) => {
            let value = bind_arg(arg)?;
            if !matches!(
                value.ty,
                Type::Text | Type::Varchar(_) | Type::Name | Type::Unknown
            ) {
                return Err(SqlError::new("0A000", "only text string_agg is supported"));
            }
            let delimiter = bind::coerce_with_context(bind_arg(separator)?, Type::Text, context)?;
            let delimiter = match delimiter.kind {
                Kind::Literal(Value::Text(s)) => s,
                Kind::Literal(Value::Null) => String::new(),
                _ => {
                    return Err(SqlError::new(
                        "0A000",
                        "string_agg requires a constant delimiter",
                    ));
                }
            };
            (
                Operation::StringAgg(delimiter),
                Some(bind::coerce_with_context(value, Type::Text, context)?),
            )
        }
        ("range_intersect_agg" | "range_agg", [arg]) => {
            let input = bind_arg(arg)?;
            let ty = input.ty;
            let op = match ty {
                Type::Unknown => {
                    return Err(SqlError::new(
                        "42725",
                        format!("function {name}(unknown) is not unique"),
                    )
                    .at(expr.position));
                }
                Type::Int4Range | Type::Range(_) | Type::Int4MultiRange | Type::MultiRange(_) => {
                    if name == "range_intersect_agg" {
                        Operation::RangeIntersection(ty)
                    } else {
                        Operation::RangeUnion(
                            multirange::union_type(ty, context.enums).ok_or_else(|| {
                                SqlError::new("0A000", "user-defined multiranges are unsupported")
                                    .at(expr.position)
                            })?,
                        )
                    }
                }
                _ => {
                    return Err(SqlError::new(
                        "42883",
                        format!("function {name}({}) does not exist", ty.display_name()),
                    )
                    .at(expr.position));
                }
            };
            (op, Some(input))
        }
        ("trim_scale", [arg]) => {
            let Some(input) = bind_aggregate(arg, columns, aliases, context, plans)? else {
                return Ok(None);
            };
            return crate::sql::numeric::rounding::Op::TrimScale
                .bind(name, vec![input])
                .map(Some);
        }
        ("variance" | "var_samp" | "var_pop" | "stddev" | "stddev_samp" | "stddev_pop", [arg]) => {
            let input = bind_arg(arg)?;
            match input.ty.domain_base().numeric_base() {
                Type::Int2 | Type::Int4 | Type::Int8 | Type::Numeric => {}
                Type::Unknown | Type::Float4 | Type::Float8 => {
                    return Err(SqlError::new(
                        "0A000",
                        format!("only integer and numeric {name} inputs are supported"),
                    )
                    .at(expr.position));
                }
                ty => {
                    return Err(SqlError::new(
                        "42883",
                        format!("function {name}({}) does not exist", ty.display_name()),
                    )
                    .at(expr.position));
                }
            }
            let op = DecimalOp::Dispersion {
                sample: !name.ends_with("_pop"),
                root: name.starts_with("stddev"),
            };
            (
                Operation::Decimal(op),
                Some(bind::coerce(input, Type::Numeric)?),
            )
        }
        ("avg", [arg]) => {
            let input = bind_arg(arg)?;
            let op = match input.ty.domain_base().base_type() {
                INTERVAL => Operation::IntervalAverage,
                Type::Numeric => Operation::Decimal(DecimalOp::Average),
                Type::Int2 | Type::Int4 | Type::Int8 => Operation::Average,
                _ => {
                    return Err(SqlError::new(
                        "0A000",
                        "only integer, numeric and interval AVG inputs are supported",
                    ));
                }
            };
            (op, Some(input))
        }
        ("\0distinct_count", [arg]) => {
            let input = bind_arg(arg)?;
            if input.ty.base_type() != Type::Scalar(crate::sql::discovery::Kind::Interval) {
                ordered_scalar(input.ty)?;
            }
            (Operation::DistinctCount, Some(input))
        }
        ("\0percentile_disc", [direct, key]) => {
            let key = bind_arg(key)?;
            ordered_scalar(key.ty)?;
            let direct = bind_arg(direct)?;
            let Kind::Literal(value) = direct.kind else {
                return Err(SqlError::new(
                    "0A000",
                    "percentile fraction must be constant",
                ));
            };
            if !matches!(
                value,
                Value::Null | Value::Integer(_) | Value::Numeric(_) | Value::Float8(_)
            ) && direct.ty != Type::Unknown
            {
                return Err(SqlError::new("42883", "invalid percentile fraction type"));
            }
            let fraction = value
                .wire_with_context(EvaluationContext::default())
                .map(|v| crate::sql::float8::input(&v).map(|x| x.get()))
                .transpose()?;
            // Reuse the sorted values across fractions with identical, stable inputs.
            let owner = plans
                .iter()
                .position(|plan| {
                    matches!(plan.operation, Operation::Percentile(..))
                        && plan.argument.as_ref() == Some(&key)
                        && plan.filter == filter
                        && !bind::volatile(&key)
                        && !filter.as_ref().is_some_and(bind::volatile)
                })
                .unwrap_or(plans.len());
            (Operation::Percentile(key.ty, fraction, owner), Some(key))
        }
        ("\0rank", args) => {
            let (direct, keys) = args.split_at(args.len() / 2);
            let mut pairs = Vec::new();
            for (direct, key) in direct.iter().zip(keys) {
                let key = bind_arg(key)?;
                ordered_scalar(key.ty)?;
                let arg = bind_arg(direct)?;
                if !matches!(arg.kind, Kind::Literal(_))
                    || !matches!(arg.ty, Type::Unknown) && arg.ty != key.ty
                {
                    return Err(SqlError::new(
                        "0A000",
                        "rank arguments must be constants matching sort key types",
                    ));
                }
                let arg = bind::coerce_with_context(arg, key.ty, context)?;
                let value = bind::evaluate(&arg, &[], &[], EvaluationContext::default())?;
                pairs.push((key, value));
            }
            (Operation::Rank(pairs), None)
        }
        ("array_agg", [arg])
        | (
            "\0array_asc_last" | "\0array_asc_first" | "\0array_desc_last" | "\0array_desc_first",
            [arg, _],
        ) => {
            let value = bind_arg(arg)?;
            if value.ty != crate::sql::tid::TYPE {
                ordered_scalar(value.ty)?;
            }
            let elem = Element::from_type(value.ty)
                .ok_or_else(|| SqlError::new("0A000", "unsupported array aggregate input"))?;
            let key = args.get(1).map(bind_arg).transpose()?;
            if let Some(k) = &key {
                ordered_scalar(k.ty)?;
            }
            (
                Operation::Collect(
                    elem,
                    key.map(Box::new),
                    name.contains("_desc_"),
                    name.ends_with("_first"),
                ),
                Some(value),
            )
        }
        ("count", []) => (Operation::Count, None),
        ("count", [arg]) => (Operation::Count, Some(bind_arg(arg)?)),
        ("json_agg", [arg]) => {
            let value = bind_arg(arg)?;
            super::super::json::check_value(value.ty)?;
            (Operation::JsonAgg, Some(value))
        }
        ("bool_or" | "bool_and" | "every", [arg]) => {
            let value = bind_arg(arg)?;
            if !matches!(value.ty, Type::Bool | Type::Unknown) {
                return Err(SqlError::new(
                    "42883",
                    format!(
                        "function {name}({}) does not exist",
                        value.ty.display_name()
                    ),
                )
                .at(expr.position));
            }
            let op = if name == "bool_or" {
                Operation::BoolOr
            } else {
                Operation::BoolAnd
            };
            (op, Some(bind::boolean_expr(value)?))
        }
        ("min" | "max", [arg]) => {
            let argument = bind_arg(arg)?;
            let argument = if argument.ty == crate::sql::network::CIDR {
                crate::sql::network::as_inet(argument)?
            } else {
                argument
            };
            let ty = argument.ty.domain_base().base_type();
            if !matches!(
                ty,
                Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Numeric
                    | Type::Float4
                    | Type::Float8
                    | Type::Timestamp(_)
                    | Type::Inet
                    | INTERVAL
                    | crate::sql::txid::XID8
                    | crate::sql::tid::TYPE
                    | Type::Enum(_)
                    | Type::PgLsn
                    | Type::Timestamptz(_)
            ) {
                return Err(SqlError::new(
                    "0A000",
                    "only integer, numeric, floating point, enum, TID, pg_lsn and timestamp MIN and MAX inputs are supported",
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
            let operation = match argument.ty.domain_base().base_type() {
                Type::Int2 | Type::Int4 => Operation::Sum(Type::Int8),
                Type::Int8 => Operation::Sum(Type::Numeric),
                INTERVAL => Operation::Sum(INTERVAL),
                Type::Numeric => Operation::Decimal(DecimalOp::Sum),
                Type::Unknown => {
                    return Err(
                        SqlError::new("42725", "function sum(unknown) is not unique")
                            .at(expr.position),
                    );
                }
                Type::Float4 | Type::Float8 => {
                    return Err(SqlError::new(
                        "0A000",
                        "only integer, numeric and interval SUM inputs are supported",
                    )
                    .at(expr.position));
                }
                ty => {
                    return Err(SqlError::new(
                        "42883",
                        format!("function sum({}) does not exist", ty.display_name()),
                    )
                    .at(expr.position));
                }
            };
            (operation, Some(argument))
        }
        (
            "sum"
            | "avg"
            | "variance"
            | "var_samp"
            | "var_pop"
            | "stddev"
            | "stddev_samp"
            | "stddev_pop"
            | "count"
            | "bool_or"
            | "bool_and"
            | "every"
            | "min"
            | "max"
            | "range_agg"
            | "range_intersect_agg",
            _,
        ) => {
            return Err(
                SqlError::new("42883", format!("{name} requires one argument")).at(expr.position),
            );
        }
        _ => return Ok(None),
    };
    let output = match operation {
        Operation::Count | Operation::DistinctCount => Type::Int8,
        Operation::Collect(elem, ..) => Type::Array(elem),
        Operation::Percentile(ty, ..) => ty,
        Operation::Rank(_) => Type::Int8,
        Operation::BoolOr | Operation::BoolAnd => Type::Bool,
        Operation::JsonAgg => Type::Json,
        Operation::StringAgg(_) => Type::Text,
        Operation::Average | Operation::Decimal(_) => Type::Numeric,
        Operation::IntervalAverage => INTERVAL,
        Operation::RangeUnion(ty) | Operation::RangeIntersection(ty) => ty,
        Operation::Sum(ty) | Operation::Min(ty) | Operation::Max(ty) => ty,
    };
    let label = match operation {
        Operation::Collect(..) => "array_agg".into(),
        Operation::DistinctCount => "count".into(),
        Operation::Percentile(..) => "percentile_disc".into(),
        Operation::Rank(_) => "rank".into(),
        _ => name.to_owned(),
    };
    let index = if let Some(index) = plans.iter().position(|p| {
        p.prefix.is_none() && p.operation == operation
            && !matches!(&operation,Operation::Rank(keys) if keys.iter().any(|(k,_)| bind::volatile(k)))
            && !matches!(&operation,Operation::Collect(_,Some(k),..) if bind::volatile(k))
            && p.filter == filter
            && !filter.as_ref().is_some_and(bind::volatile)
            && p.argument == argument
            && !argument.as_ref().is_some_and(bind::volatile)
    }) {
        index
    } else {
        if plans.len() >= 128 {
            return Err(limit("aggregate column limit exceeded"));
        }
        plans.push(Plan {
            prefix:None,
            filter,
            argument,
            operation,
        });
        plans.len() - 1
    };
    Ok(Some(Bound {
        kind: Kind::Column(columns.len() + index),
        ty: output,
        label,
    }))
}

fn ordered_scalar(ty: Type) -> Result<()> {
    if matches!(
        ty,
        Type::Uuid
            | Type::Name
            | Type::Int2
            | Type::Int4
            | Type::Int8
            | Type::Text
            | Type::Bool
            | Type::Date
            | Type::Timestamp(_)
            | Type::Timestamptz(_)
    ) {
        Ok(())
    } else {
        Err(SqlError::new("0A000", "unsupported ordered aggregate type"))
    }
}

#[derive(Default)]
pub(super) struct State {
    totals: Vec<Option<i128>>,
    retained: usize,
    distinct: BTreeMap<usize, BTreeSet<Value>>,
    percentiles: BTreeMap<usize, Vec<Value>>,
    arrays: BTreeMap<usize, Vec<(Value, Value)>>,
    extrema: BTreeMap<usize, Value>,
    strings: BTreeMap<usize, String>,
    decimals: BTreeMap<usize, DecimalState>,
    counts: BTreeMap<usize, i64>,
    intervals: BTreeMap<usize, IntervalAggregate>,
    unions: BTreeMap<usize, Vec<Value>>,
    intersections: BTreeMap<usize, (Value, usize)>,
}

impl State {
    pub(super) fn bytes(&self) -> usize {
        self.retained
            + std::mem::size_of_val(self.totals.as_slice())
            + self
                .decimals
                .values()
                .map(DecimalState::bytes)
                .sum::<usize>()
            + self.extrema.values().map(Value::bytes).sum::<usize>()
            + self.extrema.len() * (std::mem::size_of::<Value>() + 64)
            + self.counts.len() * 80
            + self.intervals.len() * (std::mem::size_of::<IntervalAggregate>() + 64)
            + self
                .strings
                .values()
                .map(|s| s.capacity() + 64)
                .sum::<usize>()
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
            if matches!(plan.operation,Operation::Percentile(_,_,owner) if owner!=index) {
                continue;
            }
            if let Some(filter) = &plan.filter {
                if bind::evaluate(filter, row, parameters, context)? != Value::Bool(true) {
                    continue;
                }
            }
            let value = plan
                .argument
                .as_ref()
                .map(|arg| bind::evaluate(arg, row, parameters, context))
                .transpose()?;
            match (&plan.operation, value) {
                (Operation::JsonAgg, Some(value)) => {
                    let output = self.strings.entry(index).or_default();
                    output.push_str(if output.is_empty() { "[" } else { ", " });
                    super::super::json::append(output, value)?;
                }
                (Operation::Collect(_, key, desc, first), Some(value)) => {
                    let values = self.arrays.entry(index).or_default();
                    if values.len() >= 10000 {
                        return Err(limit("array aggregate element limit exceeded"));
                    }
                    let key = key
                        .as_ref()
                        .map(|k| bind::evaluate(k, row, parameters, context))
                        .transpose()?
                        .unwrap_or(Value::Null);
                    self.retained = write::budget(
                        self.retained,
                        key.bytes() + value.bytes() + 2 * std::mem::size_of::<(Value, Value)>(),
                    )?;
                    values.push((key, value));
                    // Compact stable runs. A row outside the first K positions of
                    // a prefix cannot enter them when later rows are added.
                    if let Some(k) = plan.prefix
                        && values.len() >= (2 * k).max(256)
                    {
                        sort_array(values, *desc, *first);
                        for (key, value) in values.drain(k..) {
                            self.retained -= key.bytes()
                                + value.bytes()
                                + 2 * std::mem::size_of::<(Value, Value)>();
                        }
                    }
                }
                (Operation::Rank(keys), None) => {
                    let mut order = std::cmp::Ordering::Equal;
                    for (key, direct) in keys {
                        let value = bind::evaluate(key, row, parameters, context)?;
                        if order.is_eq() {
                            order = (value == Value::Null)
                                .cmp(&(direct == &Value::Null))
                                .then_with(|| crate::sql::order::compare(&value, direct));
                        }
                    }
                    *total = Some(total.unwrap_or(1) + i128::from(order.is_lt()));
                }
                (_, Some(Value::Null)) => {}
                (Operation::Percentile(..), Some(value)) => {
                    self.retained = write::budget(
                        self.retained,
                        value.bytes() + 2 * std::mem::size_of::<Value>(),
                    )?;
                    self.percentiles.entry(index).or_default().push(value);
                }
                (Operation::RangeUnion(_), Some(value)) => {
                    // An empty multirange creates an entry even though it has no
                    // components. Only a group without non-null inputs yields NULL.
                    let ranges = match self.unions.entry(index) {
                        std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                        std::collections::btree_map::Entry::Vacant(entry) => {
                            self.retained = write::budget(
                                self.retained,
                                std::mem::size_of::<Vec<Value>>() + 64,
                            )?;
                            entry.insert(Vec::new())
                        }
                    };
                    for part in multirange::components(value)? {
                        self.retained = write::budget(
                            self.retained,
                            part.bytes() + 2 * std::mem::size_of::<Value>(),
                        )?;
                        ranges.push(part);
                    }
                }
                (Operation::RangeIntersection(ty), Some(value)) => {
                    let (result, peak) = match self.intersections.remove(&index) {
                        None => (value, 0),
                        Some((previous, peak)) => {
                            (multirange::intersect(previous, value, *ty)?, peak)
                        }
                    };
                    // Grouping charges changes in retained memory monotonically.
                    let bytes = result.bytes() + std::mem::size_of::<Value>() + 64;
                    self.retained = write::budget(self.retained, bytes.saturating_sub(peak))?;
                    self.intersections.insert(index, (result, peak.max(bytes)));
                }
                (Operation::DistinctCount, Some(value)) => {
                    let value = match value {
                        Value::Scalar(crate::sql::discovery::Kind::Interval, text) => {
                            Value::Text(crate::sql::clock_types::interval_key(&text)?)
                        }
                        other => other,
                    };
                    let charge = value.bytes() + std::mem::size_of::<Value>() + 64;
                    if self.distinct.entry(index).or_default().insert(value) {
                        self.retained = write::budget(self.retained, charge)?;
                        *total = Some(total.unwrap_or(0) + 1);
                    }
                }
                (Operation::StringAgg(separator), Some(Value::Text(text))) => {
                    let seen = self.strings.contains_key(&index);
                    let output = self.strings.entry(index).or_default();
                    let sep = if seen { separator.as_str() } else { "" };
                    if output.len() + sep.len() + text.len() > MAX_BYTES {
                        return Err(limit("string_agg output limit exceeded"));
                    }
                    output.push_str(sep);
                    output.push_str(&text);
                }
                (Operation::Decimal(op), Some(Value::Numeric(n))) => {
                    self.decimals.entry(index).or_default().add(*op, n)?;
                }
                (
                    Operation::IntervalAverage | Operation::Sum(INTERVAL),
                    Some(Value::Scalar(_, text)),
                ) => {
                    self.intervals.entry(index).or_default().add(&text)?;
                }
                (Operation::Average, Some(Value::Integer(n))) => {
                    *total = Some(total.unwrap_or(0) + i128::from(n));
                    *self.counts.entry(index).or_default() += 1;
                }
                (
                    op @ (Operation::Min(_) | Operation::Max(_)),
                    Some(
                        n @ (Value::Numeric(_)
                        | Value::Enum(_)
                        | Value::Inet(_)
                        | Value::PgLsn(_)
                        | Value::Scalar(
                            crate::sql::discovery::Kind::Xid8
                            | crate::sql::discovery::Kind::Interval,
                            _,
                        )
                        | Value::Tid(..)
                        | Value::Float4(_)
                        | Value::Float8(_)),
                    ),
                ) => {
                    let best = self.extrema.entry(index).or_insert_with(|| n.clone());
                    // The PostgreSQL transition functions keep the newer value on ties.
                    let replace = match op {
                        Operation::Min(_) => crate::sql::order::compare(&n, best).is_le(),
                        _ => crate::sql::order::compare(&n, best).is_ge(),
                    };
                    if replace {
                        *best = n;
                    }
                }
                (Operation::Count, _) => *total = Some(total.unwrap_or(0) + 1),
                (Operation::BoolAnd, Some(Value::Bool(value))) => {
                    *total = Some(total.unwrap_or(1) & i128::from(value));
                }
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
                    if let Some(mut output) = self.strings.remove(&i) {
                        output.push(']');
                        super::super::json::validate(&output)?;
                        Value::Json(output)
                    } else {
                        Value::Null
                    }
                }
                None if matches!(plan.operation, Operation::StringAgg(_)) => {
                    self.strings.remove(&i).map_or(Value::Null, Value::Text)
                }
                None if matches!(plan.operation, Operation::Count | Operation::DistinctCount) => {
                    Value::Integer(0)
                }
                None if matches!(plan.operation, Operation::Collect(..)) => {
                    let Operation::Collect(element, ref key, desc, first) = plan.operation else {
                        unreachable!()
                    };
                    if let Some(mut items) = self.arrays.remove(&i) {
                        if key.is_some() {
                            sort_array(&mut items, desc, first);
                        }
                        if let Some(k) = plan.prefix {
                            items.truncate(k);
                        }
                        Value::Array(Box::new(Array {
                            element,
                            dimensions: vec![Dimension {
                                length: items.len(),
                                lower: 1,
                            }],
                            values: items.into_iter().map(|(_, v)| v).collect(),
                        }))
                    } else {
                        Value::Null
                    }
                }
                Some(n) if plan.operation == Operation::Average => Value::Numeric(
                    crate::sql::numeric::input(&n.to_string())?.divide_integer(self.counts[&i])?,
                ),
                None => match plan.operation {
                    Operation::IntervalAverage | Operation::Sum(INTERVAL) => self
                        .intervals
                        .remove(&i)
                        .unwrap_or_default()
                        .finish(plan.operation == Operation::IntervalAverage)?,

                    Operation::Rank(_) => Value::Integer(1),
                    Operation::Percentile(_, fraction, owner) => {
                        if let Some(p) = fraction
                            && !(0.0..=1.0).contains(&p)
                        {
                            return Err(SqlError::new(
                                "22003",
                                format!("percentile value {p} is not between 0 and 1"),
                            ));
                        }

                        let values = self.percentiles.entry(owner).or_default();
                        if i == owner {
                            values.sort_unstable_by(crate::sql::order::compare);
                        }
                        fraction
                            .and_then(|p| {
                                values.get(
                                    ((p * values.len() as f64).ceil() as usize).saturating_sub(1),
                                )
                            })
                            .cloned()
                            .unwrap_or(Value::Null)
                    }
                    Operation::Decimal(op) => {
                        self.decimals.remove(&i).unwrap_or_default().finish(op)?
                    }
                    Operation::RangeUnion(ty) => self
                        .unions
                        .remove(&i)
                        .map(|parts| multirange::union(parts, ty))
                        .transpose()?
                        .unwrap_or(Value::Null),
                    Operation::RangeIntersection(_) => self
                        .intersections
                        .remove(&i)
                        .map_or(Value::Null, |(value, _)| value),
                    _ => self.extrema.remove(&i).unwrap_or(Value::Null),
                },
                Some(n) if plan.operation == Operation::Sum(Type::Numeric) => {
                    Value::Numeric(crate::sql::numeric::input(&n.to_string())?)
                }
                Some(n) => {
                    let n = i64::try_from(n)
                        .map_err(|_| SqlError::new("22003", "bigint out of range"))?;
                    match plan.operation {
                        Operation::BoolOr | Operation::BoolAnd => Value::Bool(n != 0),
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

fn sort_array(items: &mut [(Value, Value)], desc: bool, first: bool) {
    items.sort_by(|(a, _), (b, _)| {
        let nulls = (*a == Value::Null).cmp(&(*b == Value::Null));
        if !nulls.is_eq() {
            if first { nulls.reverse() } else { nulls }
        } else if desc {
            b.cmp(a)
        } else {
            a.cmp(b)
        }
    });
}
