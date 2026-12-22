use super::*;

type Visitor<'a> = dyn FnMut(&[Value]) -> Result<bool> + 'a;

pub(super) fn inherit_parameters(plan: &mut PreparedSelect<'_>) {
    fn source(plan: &mut SourcePlan<'_>, types: &[Type]) {
        match &mut plan.kind {
            SourceKind::View(inner) => {
                inner.parameter_types = types.to_vec();
                inherit_parameters(inner);
            }
            SourceKind::Join(a, b, ..) => {
                source(a, types);
                source(b, types);
            }
            _ => {}
        }
    }
    for input in &mut plan.plans {
        source(input, &plan.parameter_types);
    }
}

pub(super) fn scan(
    plans: &[SourcePlan<'_>],
    parameters: &[Value],
    context: EvaluationContext,
    visit: &mut Visitor<'_>,
) -> Result<()> {
    if let [
        SourcePlan {
            kind: SourceKind::View(inner),
            ..
        },
    ] = plans
    {
        // Definitions are parameter-free, but pushed outer predicates share the query scope.
        return inner.visit_rows(parameters, context, visit);
    }
    fn contains_view(source: &SourcePlan<'_>) -> bool {
        match &source.kind {
            SourceKind::View(_) => true,
            SourceKind::Join(a, b, ..) => contains_view(a) || contains_view(b),
            _ => false,
        }
    }
    if plans.iter().any(contains_view) {
        fn product(
            plans: &[SourcePlan<'_>],
            prefix: &[Value],
            parameters: &[Value],
            context: EvaluationContext,
            visit: &mut Visitor<'_>,
            budget: &mut JoinBudget,
        ) -> Result<bool> {
            let Some((first, rest)) = plans.split_first() else {
                return visit(prefix);
            };
            let mut more = true;
            visit_source(first, 0, parameters, context, &mut |row| {
                let mut combined = prefix.to_vec();
                combined.extend_from_slice(row);
                budget.charge(&combined)?;
                more = product(rest, &combined, parameters, context, visit, budget)?;
                Ok(more)
            })?;
            Ok(more)
        }
        product(
            plans,
            &[],
            parameters,
            context,
            visit,
            &mut JoinBudget::default(),
        )?;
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

#[derive(Default)]
struct JoinBudget {
    rows: usize,
    bytes: usize,
}

impl JoinBudget {
    fn charge(&mut self, row: &[Value]) -> Result<()> {
        self.rows += 1;
        self.bytes = self
            .bytes
            .checked_add(row.iter().map(Value::bytes).sum())
            .filter(|bytes| *bytes <= MAX_BYTES)
            .ok_or_else(|| limit("cross join memory limit exceeded"))?;
        if self.rows > MAX_ROWS {
            return Err(limit("cross join row limit exceeded"));
        }
        Ok(())
    }
}

fn visit_source(
    plan: &SourcePlan<'_>,
    depth: usize,
    parameters: &[Value],
    context: EvaluationContext,
    visit: &mut Visitor<'_>,
) -> Result<()> {
    if depth > 64 {
        return Err(limit("join nesting limit exceeded"));
    }
    match &plan.kind {
        SourceKind::View(inner) => inner.visit_rows(parameters, context, visit),
        SourceKind::Join(left, right, on, kind) => {
            let nullable = matches!(kind, super::super::parser::JoinType::Left);
            if !nullable {
                if let Some((left_key, right_key)) = equality_keys(on, left.columns.len()) {
                    return visit_index_join(
                        left,
                        right,
                        (left_key, right_key),
                        depth,
                        parameters,
                        context,
                        visit,
                    );
                }
            }
            let impossible = matches!(&on.kind, Kind::Literal(Value::Bool(false) | Value::Null));
            let mut budget = JoinBudget::default();
            visit_source(left, depth + 1, parameters, context, &mut |left_row| {
                let mut matched = false;
                let mut more = true;
                if !impossible {
                    visit_source(right, depth + 1, parameters, context, &mut |right_row| {
                        let mut row = left_row.to_vec();
                        row.extend_from_slice(right_row);
                        budget.charge(&row)?;
                        if bind::evaluate(on, &row, parameters, context)? == Value::Bool(true) {
                            matched = true;
                            more = visit(&row)?;
                        }
                        Ok(more)
                    })?;
                }
                if !matched && nullable {
                    let mut row = left_row.to_vec();
                    row.extend(std::iter::repeat_n(Value::Null, right.columns.len()));
                    budget.charge(&row)?;
                    more = visit(&row)?;
                }
                Ok(more)
            })
        }
        _ => {
            for row in source_rows(plan, depth, parameters, context)? {
                if !visit(&row)? {
                    break;
                }
            }
            Ok(())
        }
    }
}

fn equality_keys(on: &Bound, width: usize) -> Option<(usize, usize)> {
    let Kind::Binary(op, a, b) = &on.kind else {
        return None;
    };
    // Cross-type comparisons can apply casts or timezone conversions.
    if op != "=" || a.ty != b.ty {
        return None;
    }
    let (Kind::Column(a), Kind::Column(b)) = (&a.kind, &b.kind) else {
        return None;
    };
    if *a < width && *b >= width {
        Some((*a, *b - width))
    } else if *b < width && *a >= width {
        Some((*b, *a - width))
    } else {
        None
    }
}

fn visit_index_join(
    left: &SourcePlan<'_>,
    right: &SourcePlan<'_>,
    keys: (usize, usize),
    depth: usize,
    parameters: &[Value],
    context: EvaluationContext,
    visit: &mut Visitor<'_>,
) -> Result<()> {
    let mut index: Option<BTreeMap<Value, Vec<Vec<Value>>>> = None;
    let mut candidates = JoinBudget::default();
    visit_source(left, depth + 1, parameters, context, &mut |left_row| {
        // Avoid building an input that an empty left side never demands. Once
        // demanded, consume the build side completely before returning a match.
        if index.is_none() {
            let mut built = BTreeMap::<Value, Vec<Vec<Value>>>::new();
            let mut budget = JoinBudget::default();
            visit_source(right, depth + 1, parameters, context, &mut |row| {
                budget.charge(row)?;
                let key = &row[keys.1];
                if *key != Value::Null {
                    // Include index nodes and duplicate-row list bookkeeping.
                    budget.bytes = budget
                        .bytes
                        .checked_add(key.bytes() + 96)
                        .filter(|bytes| *bytes <= MAX_BYTES)
                        .ok_or_else(|| limit("equality join memory limit exceeded"))?;
                    built.entry(key.clone()).or_default().push(row.to_vec());
                }
                Ok(true)
            })?;
            index = Some(built);
        }
        if left_row[keys.0] != Value::Null {
            if let Some(matches) = index.as_ref().unwrap().get(&left_row[keys.0]) {
                for right_row in matches {
                    let mut row = left_row.to_vec();
                    row.extend_from_slice(right_row);
                    candidates.charge(&row)?;
                    if !visit(&row)? {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    })
}

impl PreparedSelect<'_> {
    fn visit_rows(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut Visitor<'_>,
    ) -> Result<()> {
        if self.distinct || !self.order.is_empty() {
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
        let mut bytes = relations.bytes();
        if bytes > MAX_BYTES {
            return Err(limit("query relation-name memory limit exceeded"));
        }
        scan(&self.plans, parameters, context, &mut |row| {
            if let Some(filter) = &self.filter {
                if bind::evaluate(filter, row, parameters, context)? != Value::Bool(true) {
                    return Ok(true);
                }
            }
            let mut projected = Vec::with_capacity(self.projections.len());
            for expression in &self.projections {
                let value = bind::evaluate(expression, row, parameters, context)?;
                bytes = bytes
                    .checked_add(value.bytes())
                    .filter(|bytes| *bytes <= MAX_BYTES)
                    .ok_or_else(|| limit("query result memory limit exceeded"))?;
                projected.push(value);
            }
            seen += 1;
            if seen > offset && !visit(&projected)? {
                return Ok(false);
            }
            Ok(count.is_none_or(|count| seen < offset.saturating_add(count)))
        })
    }
}
