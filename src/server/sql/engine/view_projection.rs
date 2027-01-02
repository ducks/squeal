use super::*;

const MAX_EXPANDED_NODES: usize = 4096;

#[cfg(test)]
pub(super) fn substitute(expression: &Bound, columns: &[Bound]) -> Result<Bound> {
    expand(expression, columns, &mut 0)
}

fn expand(expression: &Bound, columns: &[Bound], visited: &mut usize) -> Result<Bound> {
    if references_volatile(expression, columns) {
        return Err(SqlError::new(
            "0A000",
            "volatile view outputs require an execution barrier",
        ));
    }
    let mut result = expression.clone();
    rewrite(&mut result, Some(columns), 0, visited)?;
    Ok(result)
}

pub(super) fn inline(mut plan: PreparedSelect<'_>) -> Result<PreparedSelect<'_>> {
    fn contains_view(source: &SourcePlan<'_>) -> bool {
        match &source.kind {
            SourceKind::View(_) => true,
            SourceKind::Join(a, b, ..) => contains_view(a) || contains_view(b),
            _ => false,
        }
    }
    let has_view = plan.plans.iter().any(contains_view);
    if has_view
        && plan.plans.iter().any(|source| {
            matches!(source.kind, SourceKind::LateralValues(_))
                || matches!(&source.kind, SourceKind::Sample(plan) if plan.projection!=sample::Projection::Direct)
                || matches!(&source.kind, SourceKind::TableFunction(function) if function.lateral)
        })
    {
        return Err(SqlError::new(
            "0A000",
            "lateral expressions with view sources are unsupported",
        ));
    }
    if !has_view {
        // A join key cast may only be defined on input rows that pass the
        // pattern predicate. Apply those restrictions before evaluating ON.
        fn has_pattern(filter: &Bound) -> bool {
            match &filter.kind {
                Kind::Binary(op, left, right) if op == "and" => {
                    has_pattern(left) || has_pattern(right)
                }
                Kind::Binary(op, ..) => matches!(op.as_str(), "~" | "!~"),
                _ => false,
            }
        }
        if plan.memberships.is_empty()
            && plan.filter.as_ref().is_some_and(has_pattern)
            && matches!(
                plan.plans.as_slice(),
                [SourcePlan {
                    kind: SourceKind::Join(_, _, _, super::super::parser::JoinType::Inner),
                    ..
                }]
            )
        {
            push_join_filters(&mut plan)?;
        }
        return Ok(plan);
    }
    // These operations depend on their original input scope. Flattening the
    // view would lose its subquery slots or move filters past a set operation.
    fn boundary(input: &SourcePlan<'_>) -> bool {
        match &input.kind {
            SourceKind::View(view) => {
                !view.memberships.is_empty()
                    || view.union.is_some()
                    || !view.group_by.is_empty()
                    || !view.aggregates.is_empty()
                    || view.having.is_some()
                    || view.plans.iter().any(boundary)
            }
            SourceKind::Join(left, right, ..) => boundary(left) || boundary(right),
            _ => false,
        }
    }
    if plan.plans.iter().any(boundary)
        || !plan.memberships.is_empty()
        || plan.having.is_some()
        || !plan.group_by.is_empty()
        || !plan.aggregates.is_empty()
    {
        check_expansion(&mut plan, &mut 0)?;
        return Ok(plan);
    }
    if plan.plans.len() != 1 || !matches!(plan.plans[0].kind, SourceKind::View(_)) {
        return inline_joins(plan);
    }
    let source = plan.plans.remove(0);
    let SourceKind::View(mut inner) = source.kind else {
        unreachable!()
    };
    let volatile = inner.projections.iter().any(bind::volatile);
    if inner.offset.is_some()
        || inner.count.is_some()
        || inner.distinct
        || !inner.order.is_empty()
        || volatile
    {
        if inner.offset.is_none() && inner.count.is_none() {
            let mut clauses = Vec::new();
            if let Some(filter) = plan.filter.take() {
                conjuncts(filter, &mut clauses);
            }
            for clause in clauses {
                if !bind::volatile(&clause) && !references_volatile(&clause, &inner.projections) {
                    let expanded = expand(&clause, &inner.projections, &mut 0)?;
                    place_filter(&mut inner, expanded)?;
                } else {
                    plan.filter = combine_filters(plan.filter.take(), Some(clause));
                }
            }
        }
        plan.plans.push(SourcePlan {
            columns: source.columns,
            kind: SourceKind::View(inner),
        });
        check_expansion(&mut plan, &mut 0)?;
        prune_inputs(&mut plan)?;
        return Ok(plan);
    }
    let mut visited = 0;
    for expression in &mut plan.projections {
        *expression = expand(expression, &inner.projections, &mut visited)?;
    }
    for (key, _) in &mut plan.order {
        if let super::super::order::Key::Expression(expression) = key {
            *expression = expand(expression, &inner.projections, &mut visited)?;
        }
    }
    let outer = plan
        .filter
        .as_ref()
        .map(|expr| expand(expr, &inner.projections, &mut visited))
        .transpose()?;
    plan.filter = combine_filters(inner.filter, outer);
    plan.plans = inner.plans;
    check_expansion(&mut plan, &mut 0)?;
    prune_inputs(&mut plan)?;
    Ok(plan)
}

fn column_mapping(columns: &[Column], offset: usize) -> Vec<Bound> {
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| Bound {
            kind: Kind::Column(index + offset),
            ty: column.ty,
            label: column.name.clone(),
        })
        .collect()
}

fn inline_joins(mut plan: PreparedSelect<'_>) -> Result<PreparedSelect<'_>> {
    fn volatile_source(source: &SourcePlan<'_>) -> bool {
        match &source.kind {
            SourceKind::View(inner) => volatile_plan(inner),
            SourceKind::NumaAllocations
            | SourceKind::Working
            | SourceKind::Recursive(_)
            | SourceKind::LateralValues(_)
            | SourceKind::Derived(..) => true,
            SourceKind::Join(a, b, on, _) => {
                bind::volatile(on) || volatile_source(a) || volatile_source(b)
            }
            SourceKind::FullUsing(..)
            | SourceKind::Sample(..)
            | SourceKind::PartitionLookup(..) => true,
            SourceKind::Series(args) | SourceKind::LateralSeries(args) => {
                args.iter().any(bind::volatile)
            }
            SourceKind::TableFunction(function) => function
                .args
                .iter()
                .chain(&function.input_filter)
                .any(bind::volatile),
            SourceKind::Inherited(..) | SourceKind::Heap(..) | SourceKind::Table(..) => false,
        }
    }
    fn volatile_plan(plan: &PreparedSelect<'_>) -> bool {
        plan.projections.iter().chain(plan.filter.iter()).chain(plan.offset.iter()).chain(plan.count.iter()).any(bind::volatile)
            || plan.order.iter().any(|(key, _)| matches!(key, super::super::order::Key::Expression(expr) if bind::volatile(expr)))
            || plan.plans.iter().any(volatile_source)
    }
    fn source(input: SourcePlan<'_>) -> Result<(SourcePlan<'_>, Vec<Bound>, Option<Bound>)> {
        match input.kind {
            SourceKind::View(mut inner) => {
                if inner.offset.is_some()
                    || inner.count.is_some()
                    || inner.distinct
                    || !inner.order.is_empty()
                    || volatile_plan(&inner)
                    || inner.plans.len() != 1
                {
                    let mapping = column_mapping(&input.columns, 0);
                    return Ok((
                        SourcePlan {
                            columns: input.columns,
                            kind: SourceKind::View(inner),
                        },
                        mapping,
                        None,
                    ));
                }
                let (physical, mapping, filter) = source(inner.plans.remove(0))?;
                let mut visited = 0;
                let projections = inner
                    .projections
                    .iter()
                    .map(|expr| expand(expr, &mapping, &mut visited))
                    .collect::<Result<_>>()?;
                let predicate = inner
                    .filter
                    .as_ref()
                    .map(|expr| expand(expr, &mapping, &mut visited))
                    .transpose()?;
                Ok((physical, projections, combine_filters(filter, predicate)))
            }
            SourceKind::Join(left, right, on, kind) => {
                if matches!(kind, super::super::parser::JoinType::Left) {
                    let (left, mut mapping, left_filter) = source(*left)?;
                    let logical_right = right.columns.clone();
                    let (physical_right, projections, right_filter) = source(*right)?;
                    // Project the nullable side before joining, so constants and COALESCE
                    // become NULL with the rest of an unmatched row.
                    let right = SourcePlan {
                        columns: logical_right,
                        kind: SourceKind::View(Box::new(PreparedSelect {
                            row_scan: None,
                            lookup_catalog: None,
                            xip: None,
                            window: None,
                            memberships: Vec::new(),
                            aggregates: Vec::new(),
                            union: None,
                            relations: Default::default(),
                            outer_parameters: Vec::new(),
                            parameter_types: Vec::new(),
                            plans: vec![physical_right],
                            filter: right_filter,
                            projections,
                            order: Vec::new(),
                            offset: None,
                            count: None,
                            with_ties: false,
                            cube: false,
                            group_by: Vec::new(),
                            having: None,
                            distinct_on: None,
                            distinct: false,
                        })),
                    };
                    mapping.extend(column_mapping(&right.columns, left.columns.len()));
                    let on = expand(&on, &mapping, &mut 0)?;
                    let mut columns = left.columns.clone();
                    columns.extend(right.columns.clone());
                    if columns.len() > MAX_SOURCE_COLUMNS {
                        return Err(limit("expanded join column limit exceeded"));
                    }
                    return Ok((
                        SourcePlan {
                            columns,
                            kind: SourceKind::Join(Box::new(left), Box::new(right), on, kind),
                        },
                        mapping,
                        left_filter,
                    ));
                }
                let (left, mut mapping, left_filter) = source(*left)?;
                let (right, right_mapping, right_filter) = source(*right)?;
                let shifted = column_mapping(&right.columns, left.columns.len());
                let mut visited = 0;
                for expression in right_mapping {
                    mapping.push(expand(&expression, &shifted, &mut visited)?);
                }
                let right_filter = right_filter
                    .as_ref()
                    .map(|expr| expand(expr, &shifted, &mut visited))
                    .transpose()?;
                let on = expand(&on, &mapping, &mut visited)?;
                let on =
                    combine_filters(combine_filters(left_filter, right_filter), Some(on)).unwrap();
                let mut columns = left.columns.clone();
                columns.extend(right.columns.clone());
                if columns.len() > MAX_SOURCE_COLUMNS {
                    return Err(limit("expanded join column limit exceeded"));
                }
                Ok((
                    SourcePlan {
                        columns,
                        kind: SourceKind::Join(Box::new(left), Box::new(right), on, kind),
                    },
                    mapping,
                    None,
                ))
            }
            kind => {
                let mapping = column_mapping(&input.columns, 0);
                Ok((
                    SourcePlan {
                        columns: input.columns,
                        kind,
                    },
                    mapping,
                    None,
                ))
            }
        }
    }
    let mut plans = Vec::new();
    let mut mapping = Vec::new();
    let mut filter = None;
    let mut width = 0;
    let mut visited = 0;
    for input in plan.plans {
        let (physical, projections, predicate) = source(input)?;
        let shifted = column_mapping(&physical.columns, width);
        width += physical.columns.len();
        if width > MAX_SOURCE_COLUMNS {
            return Err(limit("expanded join column limit exceeded"));
        }
        for expression in projections {
            mapping.push(expand(&expression, &shifted, &mut visited)?);
        }
        filter = combine_filters(
            filter,
            predicate
                .as_ref()
                .map(|expr| expand(expr, &shifted, &mut visited))
                .transpose()?,
        );
        plans.push(physical);
    }
    for expression in &mut plan.projections {
        *expression = expand(expression, &mapping, &mut visited)?;
    }
    for (key, _) in &mut plan.order {
        if let super::super::order::Key::Expression(expression) = key {
            *expression = expand(expression, &mapping, &mut visited)?;
        }
    }
    let outer = plan
        .filter
        .as_ref()
        .map(|expr| expand(expr, &mapping, &mut visited))
        .transpose()?;
    plan.filter = combine_filters(filter, outer);
    plan.plans = plans;
    push_join_filters(&mut plan)?;
    check_expansion(&mut plan, &mut 0)?;
    prune_inputs(&mut plan)?;
    Ok(plan)
}

fn push_join_filters(plan: &mut PreparedSelect<'_>) -> Result<()> {
    fn local(expression: &Bound, columns: &[Column], start: usize, end: usize) -> Result<Bound> {
        let mapping = columns
            .iter()
            .enumerate()
            .map(|(index, column)| Bound {
                kind: if (start..end).contains(&index) {
                    Kind::Column(index - start)
                } else {
                    Kind::Literal(Value::Null)
                },
                ty: column.ty,
                label: column.name.clone(),
            })
            .collect::<Vec<_>>();
        expand(expression, &mapping, &mut 0)
    }
    fn rejects_null(expression: &Bound) -> bool {
        match &expression.kind {
            Kind::Binary(op, a, b)
                if matches!(op.as_str(), "=" | "<>" | "<" | ">" | "<=" | ">=") =>
            {
                matches!(a.kind, Kind::Column(_)) || matches!(b.kind, Kind::Column(_))
            }
            _ => false,
        }
    }
    fn push(input: &mut SourcePlan<'_>, filter: Bound) -> Result<()> {
        match &mut input.kind {
            SourceKind::Join(left, right, _, kind) => {
                let mut used = BTreeSet::new();
                referenced_columns(&filter, &mut used);
                let width = left.columns.len();
                if used.iter().all(|index| *index < width) {
                    let filter = local(&filter, &input.columns, 0, width)?;
                    push(left, filter)?;
                } else if used.iter().all(|index| *index >= width)
                    && (!matches!(kind, super::super::parser::JoinType::Left)
                        || rejects_null(&filter))
                {
                    // This WHERE clause rejects the null-extended row, so retaining
                    // an outer join would preserve rows the caller always discards.
                    if rejects_null(&filter) {
                        *kind = super::super::parser::JoinType::Inner;
                    }
                    let filter = local(&filter, &input.columns, width, input.columns.len())?;
                    push(right, filter)?;
                }
            }
            SourceKind::View(inner) => {
                if inner.offset.is_none()
                    && inner.count.is_none()
                    && !references_volatile(&filter, &inner.projections)
                {
                    let expanded = expand(&filter, &inner.projections, &mut 0)?;
                    place_filter(inner, expanded)?;
                    if inner
                        .plans
                        .iter()
                        .any(|input| matches!(input.kind, SourceKind::Join(..)))
                    {
                        push_join_filters(inner)?;
                    }
                }
            }
            _ => {
                let columns = input.columns.clone();
                let projections = column_mapping(&columns, 0);
                let original = std::mem::replace(
                    input,
                    SourcePlan {
                        columns: Vec::new(),
                        kind: SourceKind::Working,
                    },
                );
                *input = SourcePlan {
                    columns,
                    kind: SourceKind::View(Box::new(PreparedSelect {
                        row_scan: None,
                        lookup_catalog: None,
                        xip: None,
                        window: None,
                        memberships: Vec::new(),
                        aggregates: Vec::new(),
                        union: None,
                        relations: Default::default(),
                        outer_parameters: Vec::new(),
                        parameter_types: Vec::new(),
                        plans: vec![original],
                        filter: Some(filter),
                        projections,
                        order: Vec::new(),
                        offset: None,
                        count: None,
                        with_ties: false,
                        cube: false,
                        group_by: Vec::new(),
                        having: None,
                        distinct_on: None,
                        distinct: false,
                    })),
                };
            }
        }
        Ok(())
    }
    let mut clauses = Vec::new();
    if let Some(filter) = plan.filter.clone() {
        conjuncts(filter, &mut clauses);
    }
    let columns = plan
        .plans
        .iter()
        .flat_map(|input| input.columns.clone())
        .collect::<Vec<_>>();
    for filter in clauses {
        if bind::volatile(&filter) {
            continue;
        }
        let mut used = BTreeSet::new();
        referenced_columns(&filter, &mut used);
        let mut start = 0;
        for input in &mut plan.plans {
            let end = start + input.columns.len();
            if used.iter().all(|index| (start..end).contains(index)) {
                let filter = local(&filter, &columns, start, end)?;
                // Keep the outer predicate too: a nullable-side pushdown must still
                // reject the unmatched NULL row produced by the outer join.
                push(input, filter)?;
                break;
            }
            start = end;
        }
    }
    Ok(())
}

fn check_expansion(plan: &mut PreparedSelect<'_>, visited: &mut usize) -> Result<()> {
    // Count inherited predicates and retained execution boundaries as one expanded plan.
    for expression in plan
        .projections
        .iter_mut()
        .chain(plan.filter.iter_mut())
        .chain(plan.group_by.iter_mut())
        .chain(plan.having.iter_mut())
        .chain(plan.aggregates.iter_mut().flat_map(|plan| plan.arguments()))
    {
        rewrite(expression, None, 0, visited)?;
    }
    for expression in plan.offset.iter_mut().chain(plan.count.iter_mut()) {
        rewrite(expression, None, 0, visited)?;
    }
    for (key, _) in &mut plan.order {
        if let super::super::order::Key::Expression(expression) = key {
            rewrite(expression, None, 0, visited)?;
        }
    }
    fn source_nodes(source: &mut SourcePlan<'_>, visited: &mut usize) -> Result<()> {
        match &mut source.kind {
            SourceKind::View(inner) => check_expansion(inner, visited)?,
            SourceKind::Join(a, b, on, _) => {
                rewrite(on, None, 0, visited)?;
                source_nodes(a, visited)?;
                source_nodes(b, visited)?;
            }
            _ => {}
        }
        Ok(())
    }
    for source in &mut plan.plans {
        source_nodes(source, visited)?;
    }
    Ok(())
}

fn combine_filters(inner: Option<Bound>, outer: Option<Bound>) -> Option<Bound> {
    match (inner, outer) {
        (Some(inner), Some(outer)) => Some(Bound {
            kind: Kind::Case(
                vec![(inner, outer)],
                Box::new(Bound {
                    kind: Kind::Literal(Value::Bool(false)),
                    ty: Type::Bool,
                    label: "?column?".into(),
                }),
                None,
            ),
            ty: Type::Bool,
            label: "?column?".into(),
        }),
        (inner, outer) => inner.or(outer),
    }
}

fn conjuncts(filter: Bound, clauses: &mut Vec<Bound>) {
    match filter.kind {
        Kind::Binary(operator, a, b) if operator == "and" => {
            conjuncts(*a, clauses);
            conjuncts(*b, clauses);
        }
        kind => clauses.push(Bound { kind, ..filter }),
    }
}

fn place_filter(plan: &mut PreparedSelect<'_>, filter: Bound) -> Result<()> {
    if let [
        SourcePlan {
            kind: SourceKind::View(inner),
            ..
        },
    ] = plan.plans.as_mut_slice()
    {
        if inner.offset.is_none()
            && inner.count.is_none()
            && !bind::volatile(&filter)
            && !references_volatile(&filter, &inner.projections)
        {
            let expanded = expand(&filter, &inner.projections, &mut 0)?;
            return place_filter(inner, expanded);
        }
    }
    plan.filter = combine_filters(plan.filter.take(), Some(filter));
    Ok(())
}

fn prune_inputs(plan: &mut PreparedSelect<'_>) -> Result<()> {
    let mut used = BTreeSet::new();
    for expression in plan.projections.iter().chain(plan.filter.iter()) {
        referenced_columns(expression, &mut used);
    }
    for (key, _) in &plan.order {
        if let super::super::order::Key::Expression(expression) = key {
            referenced_columns(expression, &mut used);
        }
    }
    fn source(input: &mut SourcePlan<'_>, mut used: BTreeSet<usize>) -> Result<()> {
        match &mut input.kind {
            SourceKind::View(inner) => {
                for (key, _) in &inner.order {
                    if let super::super::order::Key::Output(index) = key {
                        used.insert(*index);
                    }
                }
                for (index, expression) in inner.projections.iter_mut().enumerate() {
                    if !used.contains(&index) && !bind::volatile(expression) && !inner.distinct {
                        expression.kind = Kind::Literal(Value::Null);
                    }
                }
                prune_inputs(inner)?;
            }
            SourceKind::Join(left, right, on, _) => {
                referenced_columns(on, &mut used);
                let width = left.columns.len();
                let right_used = used.range(width..).map(|index| index - width).collect();
                let left_used = used.range(..width).copied().collect();
                source(left, left_used)?;
                source(right, right_used)?;
            }
            _ => {}
        }
        Ok(())
    }
    let mut offset = 0;
    for input in &mut plan.plans {
        let end = offset + input.columns.len();
        source(
            input,
            used.range(offset..end)
                .map(|index| index - offset)
                .collect(),
        )?;
        offset = end;
    }
    Ok(())
}

fn references_volatile(expression: &Bound, columns: &[Bound]) -> bool {
    let mut used = BTreeSet::new();
    referenced_columns(expression, &mut used);
    used.into_iter()
        .any(|index| columns.get(index).is_some_and(bind::volatile))
}

fn referenced_columns(expression: &Bound, used: &mut BTreeSet<usize>) {
    columns_outside(expression, &[], used);
}

pub(super) fn columns_outside(expression: &Bound, keys: &[Bound], used: &mut BTreeSet<usize>) {
    if keys.contains(expression) {
        return;
    }
    let referenced_columns =
        |expr: &Bound, used: &mut BTreeSet<usize>| columns_outside(expr, keys, used);
    match &expression.kind {
        Kind::Column(index) => {
            used.insert(*index);
        }
        Kind::Nextval(_)
        | Kind::TransactionTimestamp(_)
        | Kind::Random
        | Kind::ClockTimestamp
        | Kind::RandomUuid(_)
        | Kind::Parameter(_)
        | Kind::InferredParameter(_)
        | Kind::BackendPid
        | Kind::TempNamespace
        | Kind::RowNumber
        | Kind::ScalarSelect(_)
        | Kind::Literal(_) => {}
        Kind::ScalarArray(plan) => {
            referenced_columns(&plan.left, used);
            referenced_columns(&plan.array, used);
        }
        Kind::In(plan) => {
            referenced_columns(&plan.left, used);
            for group in &plan.groups {
                for value in &group.values {
                    referenced_columns(value, used);
                }
            }
        }
        Kind::GroupedSelect(e, ..)
        | Kind::ArrayProbe(e, ..)
        | Kind::ArraySelect(e, ..)
        | Kind::InSelect(e, ..)
        | Kind::Registered(e, ..)
        | Kind::Perform(e, ..)
        | Kind::Cast(e, _)
        | Kind::PartitionRoot(e)
        | Kind::PartitionKeyDef(e)
        | Kind::PartitionConstraintDef(e)
        | Kind::Publishable(e)
        | Kind::TableIsVisible(e)
        | Kind::TypeIsVisible(e)
        | Kind::CurrentSchemas(e)
        | Kind::ExtractEpoch(e)
        | Kind::CharLength(e, _)
        | Kind::Field(e, _)
        | Kind::ScalarOutput(_, e)
        | Kind::IntegerNot(e)
        | Kind::MacFunction(_, e)
        | Kind::GeometryProperty(_, e)
        | Kind::PathFunction(_, e)
        | Kind::Masklen(e)
        | Kind::Md5(e)
        | Kind::CaseMap(_, e)
        | Kind::Input(_, e)
        | Kind::Lag(e)
        | Kind::Justify(_, e)
        | Kind::IsFinite(e)
        | Kind::Floor(e)
        | Kind::Abs(e)
        | Kind::UnaryPlus(e)
        | Kind::UnaryMinus(e)
        | Kind::Not(e)
        | Kind::Is(e, ..) => referenced_columns(e, used),
        Kind::Binary(_, a, b)
        | Kind::Valid(a, b)
        | Kind::Subscripts(a, b, _)
        | Kind::Geometry(_, a, b)
        | Kind::Encoding(_, a, b)
        | Kind::TextSearch(_, a, b)
        | Kind::ArrayPosition(a, b)
        | Kind::TextLeft(a, b)
        | Kind::TimestampAge(a, b)
        | Kind::NullIf(a, b) => {
            referenced_columns(a, used);
            referenced_columns(b, used);
        }
        Kind::Size(_, args)
        | Kind::LargeObject(_, args)
        | Kind::Txid(_, args)
        | Kind::ArrayRows(_, args)
        | Kind::ArrayConstructor(_, args, _)
        | Kind::Exists(_, args)
        | Kind::CorrelatedScalar(_, args, _)
        | Kind::RowCompare(_, args)
        | Kind::Row(args)
        | Kind::JsonBuildObject(args)
        | Kind::Coalesce(args)
        | Kind::MinMax(_, args)
        | Kind::ColumnFunction(_, args)
        | Kind::IndexDefinition(args)
        | Kind::BitString(_, args)
        | Kind::BinaryString(_, args)
        | Kind::HashPartition(args, _)
        | Kind::Identifier(_, args, _)
        | Kind::FloatMath(_, args)
        | Kind::WidthBucket(args)
        | Kind::AclCall(_, args)
        | Kind::HashValue(_, args)
        | Kind::XmlMapping(_, args)
        | Kind::Network(_, args)
        | Kind::Zone(_, args)
        | Kind::UuidFunction(_, args)
        | Kind::TimePart(args, _)
        | Kind::Search(_, args)
        | Kind::Unicode(_, args)
        | Kind::SchemaPrivilege(args)
        | Kind::Similar(args)
        | Kind::Replace(args)
        | Kind::StringInput(args)
        | Kind::VectorInput(_, _, _, args)
        | Kind::Cash(_, args)
        | Kind::NumericInput(args)
        | Kind::TimestampInput(args)
        | Kind::ArraySlice(args)
        | Kind::ArrayInput(args)
        | Kind::MultiRange(_, args)
        | Kind::NumericCall(_, args)
        | Kind::RangeCall(_, args)
        | Kind::RangeInput(args, _)
        | Kind::EnumFunction(_, args)
        | Kind::EnumInput(args)
        | Kind::HstoreCall(_, _, _, args)
        | Kind::SqlCall(_, args)
        | Kind::UnaccentCall(_, _, args)
        | Kind::TrigramCall(_, _, _, args) => {
            for arg in args {
                referenced_columns(arg, used);
            }
        }
        Kind::Case(branches, fallback, test) => {
            if let Some(test) = test {
                referenced_columns(test, used);
            }
            for (condition, value) in branches {
                referenced_columns(condition, used);
                referenced_columns(value, used);
            }
            referenced_columns(fallback, used);
        }
    }
}

fn rewrite(
    expression: &mut Bound,
    columns: Option<&[Bound]>,
    depth: usize,
    visited: &mut usize,
) -> Result<()> {
    *visited += 1;
    if depth > 64 || *visited > MAX_EXPANDED_NODES {
        return Err(limit("view expression expansion limit exceeded"));
    }
    if let (Kind::Column(index), Some(columns)) = (&expression.kind, columns) {
        let replacement = columns
            .get(*index)
            .ok_or_else(|| limit("view output reference is out of bounds"))?;
        if replacement.ty != expression.ty {
            return Err(limit("view output reference type changed"));
        }
        let label = expression.label.clone();
        *expression = replacement.clone();
        expression.label = label;
        // Replacement columns belong to the inner plan, not the outer mapping.
        return rewrite(expression, None, depth + 1, visited);
    }
    let mut child = |bound: &mut Bound| rewrite(bound, columns, depth + 1, visited);
    match &mut expression.kind {
        Kind::Nextval(_)
        | Kind::TransactionTimestamp(_)
        | Kind::Random
        | Kind::ClockTimestamp
        | Kind::RandomUuid(_)
        | Kind::Parameter(_)
        | Kind::InferredParameter(_)
        | Kind::BackendPid
        | Kind::TempNamespace
        | Kind::RowNumber
        | Kind::ScalarSelect(_)
        | Kind::Literal(_)
        | Kind::Column(_) => {}
        Kind::ScalarArray(plan) => {
            child(&mut plan.left)?;
            child(&mut plan.array)?;
            // ANY/ALL comparisons have their own two-value row scope.
            rewrite(&mut plan.comparison, None, depth + 1, visited)?;
        }
        Kind::In(plan) => {
            child(&mut plan.left)?;
            for group in &mut plan.groups {
                for value in &mut group.values {
                    child(value)?;
                }
            }
        }
        Kind::GroupedSelect(e, ..)
        | Kind::ArrayProbe(e, ..)
        | Kind::ArraySelect(e, ..)
        | Kind::InSelect(e, ..)
        | Kind::Registered(e, ..)
        | Kind::Perform(e, ..)
        | Kind::Cast(e, _)
        | Kind::PartitionRoot(e)
        | Kind::PartitionKeyDef(e)
        | Kind::PartitionConstraintDef(e)
        | Kind::Publishable(e)
        | Kind::TableIsVisible(e)
        | Kind::TypeIsVisible(e)
        | Kind::CurrentSchemas(e)
        | Kind::ExtractEpoch(e)
        | Kind::CharLength(e, _)
        | Kind::Field(e, _)
        | Kind::ScalarOutput(_, e)
        | Kind::IntegerNot(e)
        | Kind::MacFunction(_, e)
        | Kind::GeometryProperty(_, e)
        | Kind::PathFunction(_, e)
        | Kind::Masklen(e)
        | Kind::Md5(e)
        | Kind::CaseMap(_, e)
        | Kind::Input(_, e)
        | Kind::Lag(e)
        | Kind::Justify(_, e)
        | Kind::IsFinite(e)
        | Kind::Floor(e)
        | Kind::Abs(e)
        | Kind::UnaryPlus(e)
        | Kind::UnaryMinus(e)
        | Kind::Not(e)
        | Kind::Is(e, ..) => child(e)?,
        Kind::Binary(_, a, b)
        | Kind::Valid(a, b)
        | Kind::Subscripts(a, b, _)
        | Kind::Geometry(_, a, b)
        | Kind::Encoding(_, a, b)
        | Kind::TextSearch(_, a, b)
        | Kind::ArrayPosition(a, b)
        | Kind::TextLeft(a, b)
        | Kind::TimestampAge(a, b)
        | Kind::NullIf(a, b) => {
            child(a)?;
            child(b)?;
        }
        Kind::Size(_, args)
        | Kind::LargeObject(_, args)
        | Kind::Txid(_, args)
        | Kind::ArrayRows(_, args)
        | Kind::ArrayConstructor(_, args, _)
        | Kind::Exists(_, args)
        | Kind::CorrelatedScalar(_, args, _)
        | Kind::RowCompare(_, args)
        | Kind::Row(args)
        | Kind::JsonBuildObject(args)
        | Kind::Coalesce(args)
        | Kind::MinMax(_, args)
        | Kind::ColumnFunction(_, args)
        | Kind::IndexDefinition(args)
        | Kind::BitString(_, args)
        | Kind::BinaryString(_, args)
        | Kind::HashPartition(args, _)
        | Kind::Identifier(_, args, _)
        | Kind::FloatMath(_, args)
        | Kind::WidthBucket(args)
        | Kind::AclCall(_, args)
        | Kind::HashValue(_, args)
        | Kind::XmlMapping(_, args)
        | Kind::Network(_, args)
        | Kind::Zone(_, args)
        | Kind::UuidFunction(_, args)
        | Kind::TimePart(args, _)
        | Kind::Search(_, args)
        | Kind::Unicode(_, args)
        | Kind::SchemaPrivilege(args)
        | Kind::Similar(args)
        | Kind::Replace(args)
        | Kind::StringInput(args)
        | Kind::VectorInput(_, _, _, args)
        | Kind::Cash(_, args)
        | Kind::NumericInput(args)
        | Kind::TimestampInput(args)
        | Kind::ArraySlice(args)
        | Kind::ArrayInput(args)
        | Kind::MultiRange(_, args)
        | Kind::NumericCall(_, args)
        | Kind::RangeCall(_, args)
        | Kind::RangeInput(args, _)
        | Kind::EnumFunction(_, args)
        | Kind::EnumInput(args)
        | Kind::HstoreCall(_, _, _, args)
        | Kind::SqlCall(_, args)
        | Kind::UnaccentCall(_, _, args)
        | Kind::TrigramCall(_, _, _, args) => {
            for arg in args {
                child(arg)?;
            }
        }
        Kind::Case(branches, fallback, test) => {
            if let Some(test) = test {
                child(test)?;
            }
            for (condition, value) in branches {
                child(condition)?;
                child(value)?;
            }
            child(fallback)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::parser;

    fn columns() -> Vec<Column> {
        ["id", "other"]
            .into_iter()
            .map(|name| Column {
                qualifier: None,
                name: name.into(),
                ty: Type::Int4,
            })
            .collect()
    }

    fn bound(sql: &str) -> Bound {
        bind::bind(&parser::stored_expression(sql).unwrap(), &columns()).unwrap()
    }

    #[test]
    fn substitution_preserves_case_in_and_scalar_array_row_scopes() {
        let mapping = [bound("other"), bound("id")];
        for sql in [
            "CASE WHEN id=ANY(ARRAY[1,3]) THEN other ELSE 0 END",
            "CASE WHEN id IN (1,3,other) THEN other ELSE 0 END",
            "coalesce(nullif(id,other),42)",
        ] {
            let original = bound(sql);
            let expanded = substitute(&original, &mapping).unwrap();
            for logical in [
                vec![Value::Integer(1), Value::Integer(7)],
                vec![Value::Integer(2), Value::Integer(7)],
                vec![Value::Null, Value::Integer(3)],
            ] {
                let physical = vec![logical[1].clone(), logical[0].clone()];
                assert_eq!(
                    bind::evaluate(&original, &logical, &[], EvaluationContext::default()).unwrap(),
                    bind::evaluate(&expanded, &physical, &[], EvaluationContext::default())
                        .unwrap(),
                    "{sql}"
                );
            }
            assert_eq!(expanded.label, original.label);
        }
    }

    #[test]
    fn unused_outputs_are_not_evaluated_and_invalid_mappings_fail() {
        let mapping = [
            bound("id"),
            bound("(CASE WHEN id=0 THEN 'bad' ELSE '10' END)::int"),
        ];
        let selected = substitute(&bound("id"), &mapping).unwrap();
        assert_eq!(
            bind::evaluate(
                &selected,
                &[Value::Integer(0)],
                &[],
                EvaluationContext::default()
            )
            .unwrap(),
            Value::Integer(0)
        );
        let selected = substitute(&bound("other"), &mapping).unwrap();
        assert_eq!(
            bind::evaluate(
                &selected,
                &[Value::Integer(0)],
                &[],
                EvaluationContext::default()
            )
            .err()
            .unwrap()
            .code,
            "22P02"
        );
        assert!(substitute(&bound("other"), &mapping[..1]).is_err());
        assert!(substitute(&bound("id"), &[bound("id::text")]).is_err());
        let mut huge = bound("id");
        huge.kind = Kind::Coalesce(vec![bound("id"); MAX_EXPANDED_NODES]);
        assert!(substitute(&huge, &mapping).is_err());
        let volatile = [bound("id"), bound("gen_random_uuid()")];
        assert!(substitute(&bound("id"), &volatile).is_ok());
        assert_eq!(
            substitute(&bound("other"), &volatile).err().unwrap().code,
            "0A000"
        );
    }
}
