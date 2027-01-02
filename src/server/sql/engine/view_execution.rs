use super::*;

type Visitor<'a> = dyn FnMut(&[Value]) -> Result<bool> + 'a;

pub(super) fn inherit_parameters(plan: &mut PreparedSelect<'_>) {
    fn source(plan: &mut SourcePlan<'_>, types: &[Type]) {
        match &mut plan.kind {
            SourceKind::Recursive(plan) => {
                for inner in [&mut plan.seed, &mut plan.step] {
                    inner.parameter_types = types.to_vec();
                    inherit_parameters(inner);
                }
            }
            SourceKind::View(inner) | SourceKind::Derived(inner, _) => {
                inner.parameter_types = types.to_vec();
                inherit_parameters(inner);
            }
            SourceKind::FullUsing(a, b, ..) | SourceKind::Join(a, b, ..) => {
                source(a, types);
                source(b, types);
            }
            _ => {}
        }
    }
    for inner in &mut plan.memberships {
        inner.parameter_types.clone_from(&plan.parameter_types);
        inner
            .parameter_types
            .extend(inner.outer_parameters.iter().map(|&(_, ty)| ty));
        inherit_parameters(inner);
    }
    if let Some(tail) = &mut plan.union {
        for (_, arm) in &mut tail.arms {
            arm.parameter_types.clone_from(&plan.parameter_types);
            inherit_parameters(arm);
        }
    }
    for input in &mut plan.plans {
        source(input, &plan.parameter_types);
    }
}

pub(super) fn scan(
    plans: &[SourcePlan<'_>],
    filter: Option<&Bound>,
    parameters: &[Value],
    context: EvaluationContext,
    visit: &mut Visitor<'_>,
) -> Result<()> {
    match plans {
        // Infinite timestamp series stop after filtering and OFFSET, subject to the row cap.
        [
            SourcePlan {
                kind: SourceKind::Series(args),
                ..
            },
        ] if matches!(
            args.first().map(|arg| arg.ty),
            Some(Type::Timestamp(_) | Type::Timestamptz(_))
        ) =>
        {
            return series::visit_until(args, &[], parameters, context, MAX_ROWS, |v| visit(&[v]));
        }
        [
            SourcePlan {
                kind: SourceKind::View(inner) | SourceKind::Derived(inner, false),
                ..
            },
        ] => {
            // Definitions are parameter-free, but pushed outer predicates share the query scope.
            return inner.visit_rows(parameters, context, visit);
        }
        _ => {}
    }
    if plans.iter().any(view_cursor::contains_view) {
        return view_cursor::scan(plans, parameters, context, visit);
    }
    if let [
        _,
        SourcePlan {
            kind: SourceKind::TableFunction(function @ table_function::Plan { lateral: true, .. }),
            ..
        },
    ] = plans
    {
        // Stop at the consumer's boundary, after OFFSET and joined-row
        // filtering. Sorting and grouping still drain their inputs.
        let inputs = scan_rows(&plans[..1], parameters, context)?;
        return function.visit(&inputs, filter, parameters, context, &mut |row| visit(&row));
    }
    if let Some(rows) = ordered_product::candidates(plans, filter, parameters, context)? {
        for row in rows {
            if !visit(&row)? {
                break;
            }
        }
        return Ok(());
    }
    match scan_rows(plans, parameters, context)? {
        Cow::Borrowed(rows) => {
            for row in rows {
                if !visit(row)? {
                    break;
                }
            }
        }
        Cow::Owned(rows) => {
            for row in rows {
                if !visit(&row)? {
                    break;
                }
            }
        }
    }
    Ok(())
}

// For a simple comparison against a literal the right input can be
// restricted before building the product. Keep the original column slots
// for both the comparison and the emitted rows.
fn restricted_product(
    plans: &[SourcePlan<'_>],
    filter: Option<&Bound>,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Option<Vec<Vec<Value>>>> {
    let [left, right] = plans else {
        return Ok(None);
    };
    if !matches!(left.kind, SourceKind::Derived(_, false))
        || !matches!(right.kind, SourceKind::Derived(_, false))
    {
        return Ok(None);
    }
    let Some(
        predicate @ Bound {
            kind: Kind::Binary(op, a, b),
            ..
        },
    ) = filter
    else {
        return Ok(None);
    };
    let constant = |v: &Bound| {
        matches!(v.kind, Kind::Literal(_))
            || matches!(&v.kind, Kind::Cast(inner, _) if v.ty == Type::Numeric && matches!(inner.kind, Kind::Literal(Value::Integer(_))))
    };
    let right_column = |v: &Bound| matches!(v.kind, Kind::Column(i) if i >= left.columns.len());
    if !matches!(op.as_str(), "=" | "<>" | "!=" | ">" | "<" | ">=" | "<=")
        || !(right_column(a) && constant(b) || right_column(b) && constant(a))
    {
        return Ok(None);
    }
    let lhs = source_rows(left, 0, parameters, context)?;
    let rhs = source_rows(right, 0, parameters, context)?;
    if lhs.len().saturating_mul(rhs.len()) > MAX_ROWS {
        return Err(limit("cross join row limit exceeded"));
    }
    let mut selected = Vec::new();
    let mut row = vec![Value::Null; left.columns.len()];
    for candidate in rhs {
        row.extend(candidate.iter().cloned());
        if bind::evaluate(predicate, &row, parameters, context)? == Value::Bool(true) {
            selected.push(candidate);
        }
        row.truncate(left.columns.len());
    }
    let mut rows = join_rows(selected, &lhs, None, parameters, None, context)?;
    for row in &mut rows {
        row.rotate_left(right.columns.len());
    }
    Ok(Some(rows))
}

impl PreparedSelect<'_> {
    pub(super) fn visit_rows(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut Visitor<'_>,
    ) -> Result<()> {
        if let Some(union) = &self.union {
            return union.visit(self, parameters, context, visit);
        }
        if let Some(index) = self.xip.map(usize::from) {
            let mut bytes = 0usize;
            return self.visit_single(parameters, context, &mut |row| {
                let mut expanded = row.to_vec();
                for xid in crate::sql::txid::expand(&row[index])? {
                    expanded[index] = if self.projections[index].ty == crate::sql::txid::PG_SNAPSHOT
                    {
                        crate::sql::txid::xid8(xid)
                    } else {
                        Value::Integer(xid)
                    };
                    bytes = bytes.saturating_add(expanded.iter().map(Value::bytes).sum::<usize>());
                    if bytes > MAX_BYTES {
                        return Err(limit("snapshot projection size limit exceeded"));
                    }
                    if !visit(&expanded)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            });
        }
        self.visit_single(parameters, context, visit)
    }

    pub(super) fn visit_single(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut Visitor<'_>,
    ) -> Result<()> {
        if folding::empty(self)? {
            return Ok(());
        }
        let inputs = membership::Inputs::new(&self.memberships, context.memberships);
        let work = std::sync::atomic::AtomicUsize::new(0);
        let context = EvaluationContext {
            resolver: context.resolver.or_else(|| {
                self.lookup_catalog
                    .map(|catalog| currtid::Resolver(catalog, &work))
            }),
            memberships: Some(&inputs),
            ..context
        };
        if let Some(plan) = project_set::Ordered::build(self, context.scans) {
            return plan.execute(self, parameters, context, visit);
        }
        if let Some(join) = bitmap_count_join::Plan::build(self, context.scans) {
            return join.execute(context, visit);
        }
        if let Some(join) = parameter_or::Plan::build(self, context.scans.indexscan) {
            return join.execute(context, visit);
        }
        if let Some(join) = tid_join::Plan::build(self, context.scans.hashjoin) {
            return join.execute(self, parameters, context, visit);
        }
        let table = table_plan::Plan::build(self, context.scans);
        if let Some(scan) = large_order::Scan::build(self, table.as_ref()) {
            return scan.execute(self, parameters, context, visit);
        }
        if self.distinct
            || self.window.is_some()
            || self.having.is_some()
            || !self.group_by.is_empty()
            || !self.aggregates.is_empty()
            || (!self.order.is_empty() && !table.as_ref().is_some_and(|plan| plan.ordered()))
        {
            // Consume the sort input first, but defer eligible outputs until demanded.
            self.visit_materialized(parameters, context, &mut |row| visit(&row))?;
            return Ok(());
        }
        // Planner-created projection/filter boundaries share their parent's registry.
        let relations = context.relations.unwrap_or(&self.relations);
        let context = context.with_relations(relations);
        let offset = page_count(self.offset.as_ref(), "OFFSET", parameters, context)?.unwrap_or(0);
        let count = page_count(self.count.as_ref(), "LIMIT", parameters, context)?;
        if count == Some(0) {
            return Ok(());
        }
        let mut seen = 0u64;
        let mut boundary: Option<Vec<Value>> = None;
        let mut bytes = relations.bytes();
        if bytes > MAX_BYTES {
            return Err(limit("query relation-name memory limit exceeded"));
        }
        let physical = series_plan::Plan::build(self, context.scans.hashagg);
        let tid = tid_plan::Scan::plan(self, context.scans);
        let restricted =
            restricted_product(&self.plans, self.filter.as_ref(), parameters, context)?;
        let mut project = |row: &[Value]| {
            if let Some(filter) = self.filter.as_ref().filter(|_| {
                restricted.is_none()
                    && physical.is_none()
                    && table.is_none()
                    && tid.as_ref().is_none_or(tid_plan::Scan::recheck)
            }) {
                if bind::evaluate(filter, row, parameters, context)? != Value::Bool(true) {
                    return Ok(true);
                }
            }
            let projection_context = context.with_row_number(seen);
            let mut projected = Vec::with_capacity(self.projections.len());
            for expression in &self.projections {
                let value = bind::evaluate(expression, row, parameters, projection_context)?;
                bytes = bytes
                    .checked_add(value.bytes())
                    .filter(|bytes| *bytes <= MAX_BYTES)
                    .ok_or_else(|| limit("query result memory limit exceeded"))?;
                projected.push(value);
            }
            seen += 1;
            // An index can satisfy ORDER BY without the materialized sort.
            // Continue through the last peer group in that stream as well.
            if self.with_ties && count.is_some_and(|n| seen >= offset.saturating_add(n)) {
                let keys = self
                    .order
                    .iter()
                    .map(|(key, _)| key.evaluate(row, &projected, parameters, context))
                    .collect::<Result<Vec<_>>>()?;
                if let Some(last) = &boundary {
                    if last
                        .iter()
                        .zip(&keys)
                        .any(|(a, b)| !crate::sql::order::compare(a, b).is_eq())
                    {
                        return Ok(false);
                    }
                } else {
                    bytes = write::budget(bytes, keys.iter().map(Value::bytes).sum())?;
                    boundary = Some(keys);
                }
            }
            if seen > offset && !visit(&projected)? {
                return Ok(false);
            }
            Ok(self.with_ties || count.is_none_or(|count| seen < offset.saturating_add(count)))
        };
        if let Some(rows) = &restricted {
            for row in rows {
                if !project(row)? {
                    break;
                }
            }
            return Ok(());
        }
        if let Some(plan) = &tid {
            return plan.scan(context, &mut project);
        }
        if let Some(plan) = &table {
            return plan.scan(parameters, context, &mut project);
        }
        match &physical {
            Some(plan) => plan.scan(parameters, context, &mut project),
            None => scan(
                &self.plans,
                self.filter.as_ref(),
                parameters,
                context,
                &mut project,
            ),
        }
    }
}
