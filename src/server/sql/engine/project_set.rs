//! ORDER BY on an input column can precede target-list expansion.
use super::*;
use crate::sql::parser;
use crate::sql::{order::Key, settings::ScanSettings};

pub(super) struct Ordered<'a> {
    table: &'a Table,
    function: &'a table_function::Plan,
    column: usize,
    descending: bool,
    index: Option<&'a ordered_index::Definition>,
}

impl<'a> Ordered<'a> {
    pub(super) fn build(query: &'a PreparedSelect<'_>, scans: ScanSettings) -> Option<Self> {
        let [
            SourcePlan {
                kind: SourceKind::Table(table, _),
                ..
            },
            SourcePlan {
                kind: SourceKind::TableFunction(function),
                ..
            },
        ] = query.plans.as_slice()
        else {
            return None;
        };
        let [(key, descending)] = query.order.as_slice() else {
            return None;
        };
        let sort = match key {
            Key::Output(slot) => &query.projections[*slot],
            Key::Expression(expr) => expr,
        };
        let Kind::Column(column) = sort.kind else {
            return None;
        };
        if column >= table.columns.len()
            || function.target_widths.is_empty()
            || !query.group_by.is_empty()
            || !query.aggregates.is_empty()
            || query.having.is_some()
            || query.with_ties
            || query.distinct
            || query.filter.is_some()
            || query.window.is_some()
            || !query
                .projections
                .iter()
                .all(|expr| matches!(expr.kind, Kind::Column(_)))
        {
            return None;
        }
        let index = table.ordered_indexes.iter().find(|def| {
            scans.indexscan
                && def.predicate.is_none()
                && def.expressions.is_none()
                && def.order.is_none()
                && def.columns.as_ref() == [column]
                && matches!(
                    table.columns[column].ty,
                    Type::Int2 | Type::Int4 | Type::Int8
                )
        });
        Some(Self {
            table,
            function,
            column,
            descending: *descending,
            index,
        })
    }

    pub(super) fn execute(
        &self,
        query: &PreparedSelect<'_>,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let context = context.with_relations(context.relations.unwrap_or(&query.relations));
        let offset = page_count(query.offset.as_ref(), "OFFSET", parameters, context)?.unwrap_or(0);
        let count =
            page_count(query.count.as_ref(), "LIMIT", parameters, context)?.unwrap_or(u64::MAX);
        if count == 0 {
            return Ok(());
        }
        let rows = &self.table.rows;
        let mut positions = match self.index {
            Some(index) => index.positions.clone(),
            None => {
                let mut positions = (0..rows.len()).collect::<Vec<_>>();
                positions.sort_by(|&a, &b| {
                    crate::sql::order::compare(&rows[a][self.column], &rows[b][self.column])
                });
                positions
            }
        };
        if self.descending {
            positions.reverse();
        }
        let mut bytes = 0;
        let mut seen = 0u64;
        for pos in positions {
            context.check_timeout()?;
            let input = &rows[pos];
            for targets in self.function.rows(input, parameters, context)? {
                seen += 1;
                if seen > MAX_ROWS as u64 {
                    return Err(limit("projected row limit exceeded"));
                }
                if seen <= offset {
                    continue;
                }
                let mut output = Vec::with_capacity(query.projections.len());
                for expr in &query.projections {
                    let Kind::Column(slot) = expr.kind else {
                        unreachable!()
                    };
                    let value = if slot < input.len() {
                        &input[slot]
                    } else {
                        &targets[slot - input.len()]
                    };
                    bytes = write::budget(bytes, value.bytes())?;
                    output.push(value.clone());
                }
                if !visit(&output)? || seen - offset == count {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

pub(super) fn explain(
    query: &PreparedSelect<'_>,
    context: EvaluationContext,
) -> Result<Option<Output>> {
    use crate::sql::regclass::quote;
    use explain::{detail, node, unsupported};
    if let Some(out) = explain_empty(query, context)? {
        return Ok(Some(out));
    }
    let Some(SourcePlan {
        kind: SourceKind::TableFunction(function),
        ..
    }) = query.plans.last()
    else {
        return Ok(None);
    };
    if function.target_widths.is_empty()
        || function.target_widths.contains(&1)
        || function.input_filter.is_some()
        || query.distinct
        || query.filter.is_some()
    {
        return Ok(None);
    }
    if let Some(out) = constant_order(query, function, context)? {
        return Ok(Some(out));
    }
    let ordered = Ordered::build(query, context.scans);

    let lower = match &query.plans[..] {
        [
            SourcePlan {
                kind: SourceKind::TableFunction(f),
                ..
            },
            _,
        ] if !f.target_widths.is_empty()
            && !f.target_widths.contains(&1)
            && f.input_filter.is_none() =>
        {
            Some(series_targets(f, query, None, context)?)
        }
        [_] => None,
        _ if ordered.is_some() => None,
        _ => return Ok(None),
    };
    let width = ordered.as_ref().map_or_else(
        || lower.as_ref().map_or(0, Vec::len),
        |plan| plan.table.columns.len(),
    );
    let targets = series_targets(function, query, lower.as_deref(), context)?;
    if ordered.is_none()
        && lower.is_none()
        && query
            .projections
            .iter()
            .any(|e| matches!(e.kind, Kind::Binary(..)))
    {
        return scalar_plan(query, context, &targets).map(Some);
    }
    let mut input = Vec::new();
    let mut outputs = Vec::new();
    let mut wrapped = Vec::new();
    for expr in &query.projections {
        let Kind::Column(slot) = expr.kind else {
            return Err(unsupported());
        };
        if slot < width {
            if let Some(lower) = &lower {
                let reference = format!("({})", lower[slot]);
                outputs.push(reference.clone());
                wrapped.push(reference);
                continue;
            }
            let column = quote(&query.plans[0].columns[slot].name);
            if !input.contains(&column) {
                input.push(column.clone());
            }
            outputs.push(column.clone());
            wrapped.push(column);
        } else {
            let target = targets.get(slot - width).ok_or_else(unsupported)?;
            outputs.push(target.clone());
            wrapped.push(format!("({target})"));
        }
    }
    if let Some(plan) = &ordered {
        let column = quote(&plan.table.columns[plan.column].name);
        if !input.contains(&column) {
            input.push(column.clone());
            outputs.push(column.clone());
            wrapped.push(column);
        }
    }
    let mut lines = Vec::new();
    let mut depth = 0;
    if query.count.is_some() || query.offset.is_some() {
        node(&mut lines, depth, "Limit");
        detail(&mut lines, depth, "Output", &wrapped.join(", "));
        depth += 1;
    }
    if ordered.is_none() && !query.order.is_empty() {
        let mut keys = Vec::new();
        for (key, desc) in &query.order {
            let Key::Output(i) = key else {
                return Err(unsupported());
            };
            keys.push(format!(
                "{}{}",
                wrapped[*i],
                if *desc { " DESC" } else { "" }
            ));
        }
        node(&mut lines, depth, "Sort");
        detail(&mut lines, depth, "Output", &wrapped.join(", "));
        detail(&mut lines, depth, "Sort Key", &keys.join(", "));
        depth += 1;
    }
    node(&mut lines, depth, "ProjectSet");
    detail(&mut lines, depth, "Output", &outputs.join(", "));
    depth += 1;
    if let Some(plan) = ordered {
        let SourceKind::Table(_, name) = &query.plans[0].kind else {
            unreachable!()
        };
        let table = quote(name);
        if let Some(index) = plan.index {
            let direction = if plan.descending { " Backward" } else { "" };
            node(
                &mut lines,
                depth,
                &format!(
                    "Index Scan{direction} using {} on public.{table}",
                    quote(&index.name)
                ),
            );
            let columns = plan
                .table
                .columns
                .iter()
                .map(|c| quote(&c.name))
                .collect::<Vec<_>>();
            detail(&mut lines, depth, "Output", &columns.join(", "));
        } else {
            node(&mut lines, depth, "Sort");
            detail(&mut lines, depth, "Output", &input.join(", "));
            let column = quote(&plan.table.columns[plan.column].name);
            detail(
                &mut lines,
                depth,
                "Sort Key",
                &format!(
                    "{table}.{column}{}",
                    if plan.descending { " DESC" } else { "" }
                ),
            );
            depth += 1;
            node(&mut lines, depth, &format!("Seq Scan on public.{table}"));
            detail(&mut lines, depth, "Output", &input.join(", "));
        }
    } else {
        if let Some(lower) = lower {
            node(&mut lines, depth, "ProjectSet");
            detail(&mut lines, depth, "Output", &lower.join(", "));
            depth += 1;
        }
        node(&mut lines, depth, "Result");
    }
    Ok(Some(explain::output(lines)))
}

// A private qualifier keeps expanded slots out of ordinary column lookup
// while allowing the scalar binder to refer to a target by its ordinal.
const TARGET: &str = "\0project_set";

pub(super) fn nested(expr: &Expr) -> bool {
    parser::set_target(expr)
        && matches!(&expr.kind,parser::ExprKind::Call(_,args) if args.iter().any(parser::set_target))
}

pub(super) fn bind_targets(
    lower: bool,
    group_by: &mut [Expr],
    items: &mut [Item],
    order: &mut [(Expr, bool)],
    columns: &mut Vec<Column>,
    aliases: &BTreeMap<String, String>,
    binding: BindingContext,
) -> Result<Vec<Vec<Bound>>> {
    let qualifier = if lower { "\0project_set_lower" } else { TARGET };
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    let mut bind = |e: &mut Expr| -> Result<()> {
        use crate::sql::parser::ExprKind;
        let ExprKind::Call(name, args) = &mut e.kind else {
            return Ok(());
        };
        let prefix = crate::sql::operator::unnest_prefix(name, binding);
        let (args, ty) = match name.as_str() {
            "generate_series" => {
                let plan = series::plan(name.clone(), std::mem::take(args), columns, binding)?;
                let (SourceKind::Series(args) | SourceKind::LateralSeries(args)) = plan.kind else {
                    unreachable!()
                };
                (args, plan.columns[0].ty)
            }
            op if (op == "unnest" || prefix) && args.len() == 1 => {
                let arg = bind::bind_with_aliases(&args[0], columns, aliases, binding)?;
                if prefix && !matches!(arg.ty.domain_base(), Type::Array(_)) {
                    return Ok(());
                }
                let ty = table_function::element(arg.ty)?;
                (vec![arg], ty)
            }
            _ => return Ok(()),
        };
        let slot = inputs
            .iter()
            .position(|a| a == &args && !args.iter().any(bind::volatile))
            .unwrap_or_else(|| {
                inputs.push(args);
                outputs.push(Column {
                    qualifier: Some(qualifier.into()),
                    name: if prefix {
                        "?column?".into()
                    } else {
                        name.clone()
                    },
                    ty,
                });
                outputs.len() - 1
            });
        e.kind = ExprKind::Attribute(qualifier.into(), slot, ty);
        Ok(())
    };
    fn visit(
        e: &mut Expr,
        depth: usize,
        bind: &mut impl FnMut(&mut Expr) -> Result<()>,
    ) -> Result<()> {
        use crate::sql::parser::ExprKind;
        if depth > 64 {
            return Err(limit("set target depth limit exceeded"));
        }
        match &mut e.kind {
            ExprKind::Binary(_, left, right) => {
                visit(left, depth + 1, bind)?;
                visit(right, depth + 1, bind)
            }
            ExprKind::Is(arg, ..)
            | ExprKind::Cast(arg, ..)
            | ExprKind::UnaryPlus(arg)
            | ExprKind::UnaryMinus(arg) => visit(arg, depth + 1, bind),
            ExprKind::Call(name, args) if name == "\0sum_counts" => {
                for key in &mut args[1..] {
                    visit(key, depth + 1, bind)?;
                }
                Ok(())
            }
            ExprKind::Call(name, args) if bind::int4_operator(name).is_some() => {
                for arg in args {
                    visit(arg, depth + 1, bind)?;
                }
                Ok(())
            }
            _ => bind(e),
        }
    }
    for item in items {
        if let Item::Expr(expr, _) = item {
            if lower && nested(expr) {
                let parser::ExprKind::Call(_, args) = &mut expr.kind else {
                    unreachable!()
                };
                for arg in args {
                    visit(arg, 0, &mut bind)?;
                }
            } else {
                visit(expr, 0, &mut bind)?;
            }
        }
    }
    for expr in group_by {
        visit(expr, 0, &mut bind)?;
    }
    for (expr, _) in order {
        visit(expr, 0, &mut bind)?;
    }
    columns.extend(outputs);
    Ok(inputs)
}

fn scalar_plan(
    query: &PreparedSelect<'_>,
    context: EvaluationContext,
    targets: &[String],
) -> Result<Output> {
    use explain::{detail, node, unsupported};
    fn scalar(expr: &Bound, targets: &[String], context: EvaluationContext) -> Result<String> {
        match &expr.kind {
            Kind::Column(i) => Ok(format!("({})", targets.get(*i).ok_or_else(unsupported)?)),
            Kind::Binary(op, a, b) if matches!(op.as_str(), "+" | "-" | "*" | "/") => Ok(format!(
                "({} {op} {})",
                scalar(a, targets, context)?,
                scalar(b, targets, context)?
            )),
            Kind::Literal(..) => explain::typed_expression(expr, &[], false, context),
            _ => Err(unsupported()),
        }
    }
    let render = |expr: &Bound| -> Result<(String, String)> {
        let value = scalar(expr, targets, context)?;
        let reference = if matches!(expr.kind, Kind::Column(_)) {
            value.clone()
        } else {
            format!("({value})")
        };
        Ok((value, reference))
    };
    let mut outputs = query
        .projections
        .iter()
        .map(render)
        .collect::<Result<Vec<_>>>()?;
    let mut keys = Vec::new();
    for (key, desc) in &query.order {
        let reference = match key {
            Key::Output(i) => outputs[*i].1.clone(),
            Key::Expression(e) => {
                let item = render(e)?;
                if !outputs.contains(&item) {
                    outputs.push(item.clone());
                }
                item.1
            }
        };
        keys.push(format!("{reference}{}", if *desc { " DESC" } else { "" }));
    }
    let mut lines = Vec::new();
    let mut depth = 0;
    let (output, wrapped): (Vec<_>, Vec<_>) = outputs.into_iter().unzip();
    if query.count.is_some() || query.offset.is_some() {
        node(&mut lines, depth, "Limit");
        detail(&mut lines, depth, "Output", &wrapped.join(", "));
        depth += 1;
    }
    if !keys.is_empty() {
        node(&mut lines, depth, "Sort");
        detail(&mut lines, depth, "Output", &wrapped.join(", "));
        detail(&mut lines, depth, "Sort Key", &keys.join(", "));
        depth += 1;
    }
    node(&mut lines, depth, "Result");
    detail(&mut lines, depth, "Output", &output.join(", "));
    node(&mut lines, depth + 1, "ProjectSet");
    detail(&mut lines, depth + 1, "Output", &targets.join(", "));
    node(&mut lines, depth + 2, "Result");
    Ok(explain::output(lines))
}

fn series_targets(
    function: &table_function::Plan,
    query: &PreparedSelect<'_>,
    lower: Option<&[String]>,
    context: EvaluationContext,
) -> Result<Vec<String>> {
    let mut targets = Vec::new();
    let mut start = 0;
    for &size in &function.target_widths {
        let args = function.args[start..start + size]
            .iter()
            .map(|arg| match (&arg.kind, lower) {
                (Kind::Column(index), Some(values)) => Ok(format!(
                    "({})",
                    values.get(*index).ok_or_else(explain::unsupported)?
                )),
                _ => explain::typed_expression(arg, &query.plans, false, context),
            })
            .collect::<Result<Vec<_>>>()?;
        targets.push(format!("generate_series({})", args.join(", ")));
        start += size;
    }
    Ok(targets)
}

// A set output used by GROUP BY contributes one input row per
// generated element. Independent target sets run after aggregation.
pub(super) fn grouping_slots(group_by: &[Bound], columns: usize, width: usize) -> usize {
    let mut slots = BTreeSet::new();
    for key in group_by {
        view_projection::columns_outside(key, &[], &mut slots);
    }
    slots.range(columns - width..columns).count()
}

fn empty_targets<'a>(q: &'a PreparedSelect<'_>) -> Option<&'a table_function::Plan> {
    if !q.aggregates.is_empty() || !q.group_by.is_empty() || q.having.is_some() || q.union.is_some()
    {
        return None;
    }
    let SourceKind::TableFunction(f) = &q.plans.last()?.kind else {
        return None;
    };
    (!f.target_widths.is_empty()
        && matches!(
            f.input_filter.as_ref().map(|e| &e.kind),
            Some(Kind::Literal(Value::Bool(false)))
        ))
    .then_some(f)
}

fn explain_empty(query: &PreparedSelect<'_>, context: EvaluationContext) -> Result<Option<Output>> {
    use explain::{detail, node, typed_expression, unsupported};
    if query.distinct
        || query.count.is_some()
        || !query.order.is_empty()
        || !query.aggregates.is_empty()
        || !query.group_by.is_empty()
        || query.having.is_some()
        || query.window.is_some()
    {
        return Ok(None);
    }
    let mut lines = Vec::new();
    let depth=if let Some(f)=empty_targets(query) {
        let width:usize=query.plans.iter().map(|p|p.columns.len()).sum::<usize>()-f.target_widths.len();
        let mut targets=Vec::new();
        let mut start=0;
        for &size in &f.target_widths {
            let args=&f.args[start..start+size];
            let target=if let [arg]=args {
                match &arg.kind {
                    Kind::ArrayConstructor(_,elements,_) if elements.iter().all(|e|matches!(e.kind,Kind::Literal(_)))=>(),
                    Kind::Literal(Value::Array(_))=>(),
                    _=>return Err(unsupported()),
                }
                let Value::Array(value)=bind::evaluate(arg,&[],&[],context)? else{return Err(unsupported());};
                let text=crate::sql::array::output(&value,context).replace("'","''");
                format!("unnest('{text}'::{})",arg.ty.display_name())
            }else{
                let rendered=args.iter().map(|e| typed_expression(e,&query.plans,true,context)).collect::<Result<Vec<_>>>()?;
                format!("generate_series({})",rendered.join(", "))
            };
            targets.push(target);
            start+=size;
        }
        let output=query.projections.iter().map(|e| match e.kind {
            Kind::Column(i) if i>=width=>targets.get(i-width).cloned().ok_or_else(unsupported),
            _=>Err(unsupported())
        }).collect::<Result<Vec<_>>>()?;
        node(&mut lines,0,"ProjectSet");
        detail(&mut lines,0,"Output",&output.join(", "));
        node(&mut lines,1,"Result");
        1
    }else if query.plans.len()>1 && query.plans.iter().any(|p| matches!(&p.kind,SourceKind::Derived(inner,false) if empty_targets(inner).is_some())) {
        let output=query.projections.iter().map(|e| typed_expression(e,&query.plans,true,context)).collect::<Result<Vec<_>>>()?;
        node(&mut lines,0,"Result");
        detail(&mut lines,0,"Output",&output.join(", "));
        0
    }else{return Ok(None)};
    detail(&mut lines, depth, "One-Time Filter", "false");
    Ok(Some(explain::output(lines)))
}

fn constant_order(
    query: &PreparedSelect<'_>,
    function: &table_function::Plan,
    context: EvaluationContext,
) -> Result<Option<Output>> {
    use crate::sql::regclass::quote;
    use explain::{detail, node, unsupported};
    let [source, _] = query.plans.as_slice() else {
        return Ok(None);
    };
    let SourceKind::Table(_, name) = &source.kind else {
        return Ok(None);
    };
    if query.order.is_empty()
        || !query.group_by.is_empty()
        || !query.aggregates.is_empty()
        || query.having.is_some()
        || query.offset.is_some()
        || query.count.is_some()
        || query.window.is_some()
        || !query.order.iter().all(|(key, _)| {
            let e = match key {
                Key::Output(i) => &query.projections[*i],
                Key::Expression(e) => e,
            };
            matches!(e.kind, Kind::Literal(_))
        })
    {
        return Ok(None);
    }
    let targets = series_targets(function, query, None, context)?;
    let rendered = query
        .projections
        .iter()
        .map(|expr| match expr.kind {
            Kind::Column(slot) if slot >= source.columns.len() => targets
                .get(slot - source.columns.len())
                .cloned()
                .ok_or_else(unsupported),
            Kind::Literal(Value::Text(ref value)) if expr.ty == Type::Unknown => {
                Ok(format!("'{}'::text", value.replace("'", "''")))
            }
            _ => explain::typed_expression(expr, &query.plans, false, context),
        })
        .collect::<Result<Vec<_>>>()?;
    let columns = source
        .columns
        .iter()
        .map(|c| quote(&c.name))
        .collect::<Vec<_>>();
    let mut lines = Vec::new();
    node(&mut lines, 0, "ProjectSet");
    detail(&mut lines, 0, "Output", &rendered.join(", "));
    node(
        &mut lines,
        1,
        &format!("Seq Scan on public.{}", quote(name)),
    );
    detail(&mut lines, 1, "Output", &columns.join(", "));
    Ok(Some(explain::output(lines)))
}
