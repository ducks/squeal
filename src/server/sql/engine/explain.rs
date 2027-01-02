use super::*;
use crate::sql::{order::Key, regclass::quote};

impl PreparedSelect<'_> {
    pub(super) fn scalar_result(&self) -> bool {
        self.plans.is_empty()
            && self.filter.is_none()
            && self.aggregates.is_empty()
            && self.group_by.is_empty()
            && self.having.is_none()
            && self.window.is_none()
            && self.union.is_none()
            && self.memberships.is_empty()
            && self.order.is_empty()
            && self.offset.is_none()
            && self.count.is_none()
            && !self.distinct
            && self.distinct_on.is_none()
            && self.xip.is_none()
    }
}

fn result_expression(expr: &Bound, context: EvaluationContext) -> Result<String> {
    use crate::sql::ranges::{calls::Op, plan};
    let render = |expr| result_expression(expr, context);
    Ok(match &expr.kind {
        Kind::Literal(Value::Bool(value)) => value.to_string(),
        Kind::Literal(
            value @ (Value::Date(_)
            | Value::Timestamptz(_)
            | Value::Range(_)
            | Value::Scalar(crate::sql::discovery::Kind::Interval, _)),
        ) => {
            let value = value.wire_with_context(context).ok_or_else(unsupported)?;
            format!(
                "'{}'::{}",
                value.replace('\'', "''"),
                expr.ty.display_name()
            )
        }
        Kind::Random => "random()".into(),
        Kind::Cast(inner, _)
            if matches!(
                expr.ty,
                Type::Int2 | Type::Int4 | Type::Int8 | Type::Numeric | Type::Float8
            ) =>
        {
            format!("({})::{}", render(inner)?, expr.ty.display_name())
        }
        Kind::In(plan) => scalar_membership(plan, context, render(&plan.left)?)?,
        Kind::ClockTimestamp => "clock_timestamp()".into(),
        Kind::TransactionTimestamp(None) if expr.label == "now" => "now()".into(),
        Kind::TransactionTimestamp(None) if expr.label == "current_timestamp" => {
            "CURRENT_TIMESTAMP".into()
        }
        Kind::TransactionTimestamp(Some(p)) => format!("CURRENT_TIMESTAMP({p})"),
        Kind::Cast(..) if plan::current_date(expr) => "CURRENT_DATE".into(),
        Kind::Binary(op, left, right) if matches!(op.as_str(), "and" | ">=" | ">" | "<=" | "<") => {
            format!(
                "({} {} {})",
                render(left)?,
                op.to_ascii_uppercase(),
                render(right)?
            )
        }
        Kind::RangeCall(op @ (Op::ContainsElement | Op::ElementContained), args) => {
            let symbol = if *op == Op::ContainsElement {
                "@>"
            } else {
                "<@"
            };
            format!("({} {symbol} {})", render(&args[0])?, render(&args[1])?)
        }
        _ => return Err(unsupported()),
    })
}

// An IN group has already chosen the comparison type and coerced its
// constants during binding. Never evaluate the left side for EXPLAIN.
fn scalar_membership(
    plan: &crate::sql::in_list::Plan,
    context: EvaluationContext,
    mut left: String,
) -> Result<String> {
    use crate::sql::array::{Array, Dimension, Element};
    fn literal(e: &Bound) -> bool {
        match &e.kind {
            Kind::Literal(_) => true,
            Kind::Cast(arg, _) | Kind::UnaryMinus(arg) => literal(arg),
            _ => false,
        }
    }
    let [group] = plan.groups.as_slice() else {
        return Err(unsupported());
    };
    if group.values.len() < 2
        || !matches!(
            group.left_type,
            Type::Int2
                | Type::Int4
                | Type::Int8
                | Type::Float8
                | Type::Numeric
                | Type::Oid
                | Type::Scalar(crate::sql::discovery::Kind::OidVector)
        )
        || !group.values.iter().all(literal)
    {
        return Err(unsupported());
    }
    let element = Element::from_type(group.left_type).ok_or_else(unsupported)?;
    let array = Array {
        element,
        dimensions: vec![Dimension {
            lower: 1,
            length: group.values.len(),
        }],
        values: group
            .values
            .iter()
            .map(|x| bind::evaluate(x, &[], &[], context))
            .collect::<Result<_>>()?,
    };
    let values = crate::sql::array::output(&array, context);
    if plan.left.ty != group.left_type {
        left = format!("({left})::{}", group.left_type.display_name());
    }
    let op = if plan.negate { "<> ALL" } else { "= ANY" };
    Ok(format!(
        "({left} {op} ('{values}'::{}))",
        element.display_name()
    ))
}

pub(super) fn plan(
    query: &PreparedSelect<'_>,
    context: EvaluationContext,
    verbose: bool,
) -> Result<Output> {
    if let Some(scan) = &query.row_scan {
        if verbose
            || query.cube
            || query.distinct
            || query.count.is_some()
            || query.offset.is_some()
            || !query.order.is_empty()
            || !query.aggregates.is_empty()
            || !query.group_by.is_empty()
            || query.window.is_some()
            || query.union.is_some()
        {
            return Err(unsupported());
        }
        return Ok(scan.explain());
    }
    if query.cube {
        return Err(unsupported());
    }
    if verbose {
        if let Some(plan) = ordered_sum::Plan::build(query, context.scans) {
            return plan.explain(query, context);
        }
        if let Some(plan) = project_set::explain(query, context)? {
            return Ok(plan);
        }
        if let Some(count) = distinct_count::Plan::build(query, context.scans.hashagg) {
            return Ok(count.explain());
        }
        if !query.scalar_result() {
            let plan = table_plan::Plan::build(query, context.scans).ok_or_else(unsupported)?;
            return plan.verbose(query, context);
        }
        let expressions = query
            .projections
            .iter()
            .map(|expr| result_expression(expr, context))
            .collect::<Result<Vec<_>>>()?;
        let mut lines = Vec::new();
        node(&mut lines, 0, "Result");
        detail(&mut lines, 0, "Output", &expressions.join(", "));
        return Ok(output(lines));
    }
    if let Some(out) = lateral_spatial::explain_plan(query, context)? {
        return Ok(out);
    }
    let scans = context.scans;
    if let Some(plan) = distinct_routines::Plan::build(query, context) {
        return Ok(plan.explain());
    }
    if let Some(plan) = parallel_distinct::Plan::build(query, scans) {
        return Ok(plan.explain());
    }
    if let Some(workers) = parallel_group::workers(query, scans) {
        return parallel_group::explain(query, workers);
    }
    if folding::empty(query)? {
        let mut lines = Vec::new();
        node(&mut lines, 0, "Result");
        detail(&mut lines, 0, "One-Time Filter", "false");
        return Ok(output(lines));
    }
    if let Some(merge) = merge_counts::Plan::build(query, scans.hashjoin) {
        return Ok(merge.explain());
    }
    if let Some(plan) = bitmap_count_join::Plan::build(query, scans) {
        return plan.explain(query);
    }
    if let Some(plan) = parameter_or::Plan::build(query, scans.indexscan) {
        return Ok(plan.explain());
    }
    if let Some(plan) = tid_join::Plan::build(query, scans.hashjoin) {
        return plan.explain(query);
    }
    if let Some(plan) = sample::explain(query, context)? {
        return Ok(plan);
    }
    if let Some(plan) = predicate::explain(query)? {
        return Ok(plan);
    }
    let plain = distinct_on::plain_order(query, scans);
    if let Some(plan) = distinct_on::Plan::choose(query, scans, &plain) {
        return plan.explain();
    }
    if let Some(scan) = tid_plan::Scan::plan(query, scans) {
        return scan.explain(query);
    }
    if let Some(plan) = table_plan::dependent::explain_series(query, scans) {
        return Ok(plan);
    }
    if let Some(scan) = table_plan::Plan::build(query, scans) {
        scan.explain(query, context)
    } else {
        series_plan::explain(query, scans.hashagg)
    }
}

pub(super) fn unsupported() -> SqlError {
    SqlError::new("0A000", "EXPLAIN requires a supported scan plan")
}

pub(super) fn sort_key(expr: &Bound, query: &PreparedSelect<'_>) -> Result<String> {
    let key = expression(expr, &query.plans, true)?;
    Ok(if matches!(expr.kind, Kind::Column(_)) {
        key
    } else {
        format!("({key})")
    })
}

pub(super) fn sort(
    lines: &mut Vec<String>,
    depth: usize,
    query: &PreparedSelect<'_>,
) -> Result<()> {
    let mut keys = Vec::new();
    for (key, descending) in &query.order {
        let expr = match key {
            Key::Output(slot) => &query.projections[*slot],
            Key::Expression(expr) => expr,
        };
        let mut key = sort_key(expr, query)?;
        if *descending {
            key.push_str(" DESC");
        }
        keys.push(key);
    }
    node(lines, depth, "Sort");
    detail(lines, depth, "Sort Key", &keys.join(", "));
    Ok(())
}

pub(super) fn output(lines: Vec<String>) -> Output {
    Output {
        is_query: true,
        relations: Default::default(),
        columns: vec![Column {
            qualifier: None,
            name: "QUERY PLAN".into(),
            ty: Type::Text,
        }],
        rows: lines
            .into_iter()
            .map(|line| vec![Value::Text(line)])
            .collect(),
        tag: "EXPLAIN".into(),
    }
}

pub(super) fn node(lines: &mut Vec<String>, depth: usize, name: &str) {
    lines.push(if depth == 0 {
        name.into()
    } else {
        format!("{}->  {name}", " ".repeat(depth * 6 - 4))
    });
}
pub(super) fn detail(lines: &mut Vec<String>, depth: usize, label: &str, value: &str) {
    lines.push(format!("{}{label}: {value}", " ".repeat(depth * 6 + 2)));
}

pub(super) fn expression(
    expr: &Bound,
    sources: &[SourcePlan<'_>],
    qualify: bool,
) -> Result<String> {
    let qualify = qualify
        && (sources.len() > 1
            || matches!(
                sources.first().map(|source| &source.kind),
                Some(SourceKind::Join(..))
            ));
    typed_expression(expr, sources, qualify, EvaluationContext::default())
}

pub(super) fn typed_expression(
    expr: &Bound,
    sources: &[SourcePlan<'_>],
    qualify: bool,
    context: EvaluationContext,
) -> Result<String> {
    let render = |e| typed_expression(e, sources, qualify, context);
    Ok(match &expr.kind {
        Kind::Parameter(i) => format!("${}", i + 1),
        Kind::Random => "random()".into(),
        Kind::Column(i) => {
            let col = sources
                .iter()
                .flat_map(|source| source.columns.iter())
                .nth(*i)
                .ok_or_else(unsupported)?;
            let name = quote(&col.name);
            if qualify {
                format!(
                    "{}.{name}",
                    quote(col.qualifier.as_deref().ok_or_else(unsupported)?)
                )
            } else {
                name
            }
        }
        Kind::Literal(Value::Date(_) | Value::Scalar(crate::sql::discovery::Kind::Interval, _)) => {
            result_expression(expr, context)?
        }
        Kind::Literal(Value::Scalar(
            crate::sql::discovery::Kind::Point
            | crate::sql::discovery::Kind::Box
            | crate::sql::discovery::Kind::Circle
            | crate::sql::discovery::Kind::Polygon,
            value,
        )) => {
            format!("'{value}'::{}", expr.ty.name())
        }
        Kind::RangeCall(_, args) if gist::range::expression(expr).is_some() => {
            format!("int4range({}, {})", render(&args[0])?, render(&args[1])?)
        }
        Kind::RangeCall(crate::sql::ranges::calls::Op::Construct(Type::Int4Range), args)
            if args.iter().all(|a| matches!(a.kind, Kind::Literal(_))) =>
        {
            let Value::Int4Range(r) = bind::evaluate(expr, &[], &[], EvaluationContext::default())?
            else {
                return Err(unsupported());
            };
            format!("'{}'::int4range", r.output())
        }
        Kind::RangeCall(crate::sql::ranges::calls::Op::Construct(gist::range::NUMERIC), _)
            if gist::range::key(expr) =>
        {
            let Value::Range(r) = bind::evaluate(expr, &[], &[], context)? else {
                return Err(unsupported());
            };
            format!("'{}'::numrange", r.output(Default::default()))
        }
        Kind::Literal(Value::Range(r)) if r.kind == crate::sql::ranges::Kind::Numeric => {
            format!("'{}'::numrange", r.output(Default::default()))
        }
        Kind::Literal(Value::Range(r)) if crate::sql::ranges::btree(expr.ty) => {
            let crate::sql::ranges::Kind::User(oid, _) = r.kind else {
                return Err(unsupported());
            };
            let name = &context
                .enums
                .and_then(|registry| registry.definitions.get(&oid))
                .ok_or_else(unsupported)?
                .name;
            format!(
                "'{}'::{}",
                r.output(Default::default()).replace("'", "''"),
                quote(name)
            )
        }
        Kind::Literal(Value::Int4Range(r)) => format!("'{}'::int4range", r.output()),
        Kind::Literal(Value::MultiRange(parts))
            if expr.ty == crate::sql::ranges::multirange::NUMERIC =>
        {
            format!(
                "'{}'::nummultirange",
                crate::sql::ranges::multirange::output(parts, Default::default())
            )
        }
        Kind::Literal(Value::Int4MultiRange(m)) => {
            format!("'{}'::int4multirange", m.output())
        }
        Kind::RangeCall(..) | Kind::MultiRange(..) if gist::range::condition(expr).is_some() => {
            let (op, a, b) = gist::range::condition(expr).ok_or_else(unsupported)?;
            format!("({} {op} {})", render(a)?, render(b)?)
        }
        Kind::Literal(value @ (Value::Timestamp(_) | Value::Timestamptz(_))) => {
            view_definition::timestamp_literal(value, expr.ty, context)?
        }
        Kind::Zone(crate::sql::zone_call::Operation::AtTimestamp, args) => match args.as_slice() {
            [value] => format!("({} AT LOCAL)", render(value)?),
            [zone, value] => format!("({} AT TIME ZONE {})", render(value)?, render(zone)?),
            _ => return Err(unsupported()),
        },
        Kind::Zone(crate::sql::zone_call::Operation::Timestamp, args) => {
            let values = args.iter().map(render).collect::<Result<Vec<_>>>()?;
            format!("timezone({})", values.join(", "))
        }
        Kind::Literal(Value::Scalar(crate::sql::discovery::Kind::Bpchar, s)) => {
            format!("'{}'::bpchar", s.replace('\'', "''"))
        }
        Kind::Literal(Value::Bool(b)) => b.to_string(),
        Kind::Cast(inner, _)
            if !qualify
                && matches!(inner.ty, Type::Character(_))
                && expr.ty == Type::Scalar(crate::sql::discovery::Kind::Bpchar)
                && matches!(inner.kind, Kind::Column(_)) =>
        {
            render(inner)?
        }
        Kind::Cast(inner, _) if expr.ty == Type::Text && matches!(inner.ty, Type::Collated(_)) => {
            render(inner)?
        }
        Kind::Cast(inner, _)
            if expr.ty == Type::Scalar(crate::sql::discovery::Kind::Bpchar)
                && inner.ty.string_cast_type() == Type::Text =>
        {
            format!("({})::bpchar", render(inner)?)
        }
        Kind::Literal(Value::Tid(b, o)) => format!("'({b},{o})'::tid"),
        Kind::Network(name, args)
            if name == "inet" && args.len() == 1 && args[0].ty == crate::sql::network::CIDR =>
        {
            format!("({})::inet", render(&args[0])?)
        }
        Kind::Literal(Value::Inet(ip)) => format!("'{}'::inet", ip.output(false)),
        Kind::Literal(Value::Uuid(v)) => format!("'{}'::uuid", v.output()),
        Kind::Literal(Value::Numeric(number)) if number.output().contains('.') => {
            let text = number.output();
            if text.starts_with('-') {
                format!("({text})")
            } else {
                text
            }
        }
        Kind::Literal(Value::Numeric(n)) => format!("'{}'::numeric", n.output()),
        Kind::Cast(inner, _)
            if matches!(inner.kind, Kind::Literal(Value::Integer(_)))
                && matches!(
                    expr.ty,
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Numeric
                ) =>
        {
            match bind::evaluate(expr, &[], &[], context)? {
                Value::Integer(n) => partition_constraint::integer(n, expr.ty),
                Value::Numeric(n) => format!("'{}'::numeric", n.output()),
                _ => return Err(unsupported()),
            }
        }
        Kind::Literal(Value::Integer(n)) if matches!(expr.ty, Type::Int2 | Type::Int8) => {
            partition_constraint::integer(*n, expr.ty)
        }
        Kind::Cast(inner, _)
            if matches!(expr.ty, Type::Float4 | Type::Float8)
                && matches!(
                    inner.kind,
                    Kind::Literal(Value::Integer(_) | Value::Numeric(_))
                ) =>
        {
            let literal = Bound {
                ty: expr.ty,
                kind: Kind::Literal(bind::evaluate(expr, &[], &[], context)?),
                label: String::new(),
            };
            typed_expression(&literal, sources, qualify, context)?
        }
        Kind::Literal(Value::Integer(n)) if expr.ty == Type::Int4 && *n < 0 => {
            partition_constraint::integer(*n, Type::Int4)
        }
        Kind::Literal(Value::Integer(n)) => n.to_string(),
        Kind::Literal(Value::Enum(value)) => {
            let name = &context
                .enums
                .and_then(|r| r.definition(value.oid))
                .ok_or_else(unsupported)?
                .name;
            format!("'{}'::{}", value.label.replace('\'', "''"), quote(name))
        }
        Kind::Literal(Value::Float8(n)) => {
            format!("'{}'::double precision", crate::sql::float8::render(*n, 1))
        }
        Kind::Literal(Value::Float4(n)) => format!("'{}'::real", crate::sql::float4::render(*n, 1)),
        Kind::Literal(Value::Text(s)) if matches!(expr.ty, Type::Text | Type::Name) => {
            format!("'{}'::{}", s.replace('\'', "''"), expr.ty.name())
        }
        Kind::Literal(value) if *value != Value::Null => {
            let literal = value.wire_with_context(context).ok_or_else(unsupported)?;
            format!(
                "'{}'::{}",
                literal.replace('\'', "''"),
                expr.ty.display_name()
            )
        }
        Kind::Similar(args) if expr.ty == Type::Bool => {
            let [input, pattern, escape] = args.as_slice() else {
                return Err(unsupported());
            };
            let (Kind::Literal(Value::Text(p)), Kind::Literal(Value::Text(e))) =
                (&pattern.kind, &escape.kind)
            else {
                return Err(unsupported());
            };
            let translated = crate::sql::similar::pattern(p, e)?;
            format!(
                "({} ~ '{}'::text)",
                render(input)?,
                translated.replace("'", "''")
            )
        }
        Kind::Binary(op, _, _) if matches!(op.as_str(), "or" | "and") => {
            let mut terms = Vec::new();
            let mut pending = vec![expr];
            while let Some(term) = pending.pop() {
                if let Kind::Binary(next, a, b) = &term.kind {
                    if next == op {
                        pending.push(b);
                        pending.push(a);
                        continue;
                    }
                }
                terms.push(render(term)?);
            }
            format!(
                "({})",
                terms.join(if op == "or" { " OR " } else { " AND " })
            )
        }
        Kind::GeometryProperty(
            crate::sql::geometry::Property::Circle(crate::sql::functions::Function::CircleArea),
            arg,
        ) => format!("area({})", render(arg)?),
        Kind::GeometryProperty(crate::sql::geometry::Property::Center, arg)
            if arg.ty == Type::Scalar(crate::sql::discovery::Kind::Polygon) =>
        {
            format!("poly_center({})", render(arg)?)
        }
        Kind::Binary(op, a, b)
            if op == "[]"
                && matches!(
                    a.ty,
                    crate::sql::geometry::spatial::POINT | crate::sql::geometry::spatial::BOX
                ) =>
        {
            let base = render(a)?;
            if matches!(a.kind, Kind::Column(_)) {
                format!("{base}[{}]", render(b)?)
            } else {
                format!("({base})[{}]", render(b)?)
            }
        }
        Kind::RowCompare(op, pairs) => {
            let mut left = Vec::new();
            let mut right = Vec::new();
            for pair in pairs {
                let Kind::Binary(_, a, b) = &pair.kind else {
                    return Err(unsupported());
                };
                left.push(render(a)?);
                right.push(match &b.kind {
                    Kind::Literal(Value::Null) => format!("NULL::{}", b.ty.display_name()),
                    Kind::Cast(arg, _)
                        if b.ty == Type::Oid
                            && matches!(arg.kind, Kind::Literal(Value::Integer(_))) =>
                    {
                        let Value::Integer(n) = bind::evaluate(b, &[], &[], context)? else {
                            return Err(unsupported());
                        };
                        format!("'{n}'::oid")
                    }
                    Kind::Literal(Value::Integer(n)) if b.ty == Type::Oid => format!("'{n}'::oid"),
                    _ => render(b)?,
                });
            }
            format!("(ROW({}) {op} ROW({}))", left.join(", "), right.join(", "))
        }
        Kind::Binary(op, a, b) if op == "starts_with" => {
            format!("starts_with({}, {})", render(a)?, render(b)?)
        }
        Kind::Binary(op, a, b) => {
            let op = match op.as_str() {
                "!=" => "<>",
                other => other,
            };
            format!("({} {op} {})", render(a)?, render(b)?)
        }
        Kind::Is(arg, None, negate) => format!(
            "({} IS {}NULL)",
            render(arg)?,
            if *negate { "NOT " } else { "" }
        ),
        Kind::In(list)
            if matches!(
                list.left.ty,
                Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Oid
                    | Type::Scalar(crate::sql::discovery::Kind::OidVector)
            ) =>
        {
            scalar_membership(list, context, render(&list.left)?)?
        }
        Kind::ScalarArray(plan) if table_plan::ordered::integer_array(plan) => {
            let value = match bind::evaluate(&plan.array, &[], &[], context)? {
                Value::Array(a) => format!("'{}'", crate::sql::array::output(&a, context)),
                Value::Null => "NULL".to_string(),
                _ => return Err(unsupported()),
            };
            format!(
                "({} = ANY ({value}::{}))",
                render(&plan.left)?,
                plan.array.ty.display_name()
            )
        }
        Kind::In(_) | Kind::ScalarArray(_) => {
            let (left, op, values) = super::tid_plan::alternatives(expr).ok_or_else(unsupported)?;
            let elements = values
                .iter()
                .map(|v| match v {
                    Value::Null => Ok(String::from("NULL")),
                    Value::Tid(b, o) => Ok(format!(r#""({b},{o})""#)),
                    _ => Err(unsupported()),
                })
                .collect::<Result<Vec<_>>>()?;
            format!(
                "({} {op} ANY ('{{{}}}'::tid[]))",
                render(left)?,
                elements.join(",")
            )
        }
        Kind::Cast(arg, _)
            if expr.ty.is_numeric()
                || expr.ty.base_type() == Type::Scalar(crate::sql::discovery::Kind::Bpchar) =>
        {
            let ty = crate::sql::column_functions::format_type(
                expr.ty.oid() as u32,
                Some(expr.ty.typmod()),
                context,
            )?;
            format!("({})::{ty}", render(arg)?)
        }
        Kind::Cast(arg, _) => format!("({})::{}", render(arg)?, expr.ty.display_name()),
        _ => return Err(unsupported()),
    })
}

pub(super) fn clauses(
    lines: &mut Vec<String>,
    depth: usize,
    name: &str,
    clauses: &[&Bound],
    sources: &[SourcePlan<'_>],
    enums: Option<&crate::sql::enums::Registry>,
) -> Result<()> {
    clauses_with_context(
        lines,
        depth,
        name,
        clauses,
        sources,
        EvaluationContext {
            enums,
            ..Default::default()
        },
    )
}

pub(super) fn clauses_with_context(
    lines: &mut Vec<String>,
    depth: usize,
    name: &str,
    clauses: &[&Bound],
    sources: &[SourcePlan<'_>],
    context: EvaluationContext,
) -> Result<()> {
    let filters = clauses
        .iter()
        .map(|filter| {
            if name == "Index Cond"
                && let Kind::Binary(op, a, b) = &filter.kind
                && matches!(op.as_str(), "<@" | "&&")
                && matches!(a.kind, Kind::Literal(Value::Array(_)))
                && matches!(b.kind, Kind::Column(_))
            {
                let mut commuted = (*filter).clone();
                commuted.kind = Kind::Binary(
                    if op == "<@" { "@>".into() } else { op.clone() },
                    b.clone(),
                    a.clone(),
                );
                return typed_expression(&commuted, sources, false, context);
            }
            if name == "Recheck Cond" {
                if let Kind::Binary(op, a, b) = &filter.kind {
                    if let ("=", Kind::Literal(Value::Bool(truth))) = (op.as_str(), &b.kind) {
                        let value = typed_expression(a, sources, false, context)?;
                        return Ok(if *truth {
                            value
                        } else {
                            format!("(NOT {value})")
                        });
                    }
                }
            }
            typed_expression(filter, sources, false, context)
        })
        .collect::<Result<Vec<_>>>()?;
    let text = match filters.as_slice() {
        [] => return Ok(()),
        [one] => one.clone(),
        _ => format!("({})", filters.join(" AND ")),
    };
    detail(lines, depth, name, &text);
    Ok(())
}

pub(super) fn conflict_json(
    relation: &str,
    alias: &str,
    action: &str,
    names: &[String],
    filter: Option<&str>,
) -> Output {
    use serde_json::json;
    // PostgreSQL keeps arrays of scalar names inline and prints plan objects
    // on separate lines in insertion order.
    let mut fields = vec![
        ("Node Type", json!("ModifyTable").to_string()),
        ("Operation", json!("Insert").to_string()),
        ("Parallel Aware", "false".into()),
        ("Async Capable", "false".into()),
        ("Relation Name", json!(relation).to_string()),
        ("Alias", json!(alias).to_string()),
        ("Disabled", "false".into()),
        ("Conflict Resolution", json!(action).to_string()),
    ];
    if !names.is_empty() {
        let list = names
            .iter()
            .map(|n| json!(n).to_string())
            .collect::<Vec<_>>()
            .join(", ");
        fields.push(("Conflict Arbiter Indexes", format!("[{list}]")));
    }
    if let Some(filter) = filter {
        fields.push(("Conflict Filter", json!(filter).to_string()));
    }
    fields.push((
        "Plans",
        r#"[
        {
          "Node Type": "Result",
          "Parent Relationship": "Outer",
          "Parallel Aware": false,
          "Async Capable": false,
          "Disabled": false
        }
      ]"#
        .into(),
    ));
    let fields = fields
        .into_iter()
        .map(|(k, v)| format!("      \"{k}\": {v}"))
        .collect::<Vec<_>>()
        .join(",\n");
    let json = format!("[\n  {{\n    \"Plan\": {{\n{fields}\n    }}\n  }}\n]");
    Output {
        is_query: true,
        columns: vec![Column {
            qualifier: None,
            name: "QUERY PLAN".into(),
            ty: Type::Json,
        }],
        rows: vec![vec![Value::Json(json)]],
        relations: Default::default(),
        tag: "EXPLAIN".into(),
    }
}
