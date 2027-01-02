use super::*;
use crate::sql::parser::{ExprKind, exists::local};
use std::sync::atomic::{AtomicUsize, Ordering};

// An inner match, including an ambiguous one, hides any outer column.
// Leave the probe unqualified so normal outer binding handles ambiguity.
pub(super) fn resolve_exists(
    select: &mut Select,
    catalog: &Catalog,
    columns: &[Column],
    visible: &[usize],
    path: crate::sql::SearchPath,
) -> Result<()> {
    if columns.is_empty()
        || !select
            .memberships
            .iter()
            .any(|q| q.exists_keys.is_some() && q.filter.is_some())
    {
        return Ok(());
    }
    let mut resolve = |expr: &mut Expr| {
        let ExprKind::Exists(slot, outer) = &mut expr.kind else {
            return Ok(());
        };
        let query = select
            .memberships
            .get_mut(*slot)
            .ok_or_else(|| limit("invalid EXISTS slot"))?;
        if query.filter.is_none() {
            return Ok(());
        }
        let mut inner = BTreeSet::new();
        for source in &query.sources {
            let (Source::Table(name, _) | Source::Only(name, _)) = source else {
                return Ok(());
            };
            let view;
            let columns = if let Some(def) = catalog
                .views
                .get(&name.name)
                .filter(|_| path.public_visible(name.schema.as_deref()))
            {
                view = view_query::StoredQuery::decode(def.as_bytes())?;
                view.columns()
            } else if name.catalog_visible() && name.name == crate::sql::regclass::NUMA_VIEW {
                return Ok(());
            } else {
                &lookup_table(catalog, name, path)?.columns
            };
            inner.extend(columns.iter().map(|c| c.name.clone()));
            if inner.len() > MAX_SOURCE_COLUMNS {
                return Err(limit("cross join column limit exceeded"));
            }
        }
        let bare_outer = |name: &str| {
            !inner.contains(name) && visible.iter().any(|&index| columns[index].name == name)
        };
        crate::sql::parser::exists::extend_keys(query, outer, bare_outer)?;
        if outer.is_empty() {
            return Ok(());
        }
        let Some(mut filter) = query.filter.take() else {
            return Ok(());
        };
        let mut correlated = false;
        view_query::expressions(&mut filter, &mut |e| {
            correlated |= match &e.kind {
                ExprKind::Column(Some(q), _) => !query.sources.iter().any(|s| local(s, q)),
                ExprKind::Column(None, n) => bare_outer(n),
                _ => false,
            };
            Ok(())
        })?;
        if correlated {
            // The remaining predicate depends on the outer row. Restore all
            // equality tests so the parameterized scan checks the same row.
            let keys = query.items.split_off(query.items.len() - outer.len());
            for (key, probe) in keys.into_iter().zip(outer.drain(..)).rev() {
                let Item::Expr(key, _) = key else {
                    return Err(limit("invalid EXISTS key"));
                };
                let eq = Expr {
                    position: key.position,
                    kind: ExprKind::Binary("=".into(), Box::new(key), Box::new(probe)),
                };
                filter = Expr {
                    position: eq.position,
                    kind: ExprKind::Binary("and".into(), Box::new(eq), Box::new(filter)),
                };
            }
            query.exists_keys = Some(0);
        }
        query.filter = Some(filter);
        Ok(())
    };
    for item in &mut select.items {
        if let Item::Expr(expr, _) = item {
            view_query::expressions(expr, &mut resolve)?;
        }
    }
    for expr in select
        .filter
        .iter_mut()
        .chain(&mut select.having)
        .chain(&mut select.group_by)
        .chain(select.order.iter_mut().map(|(e, _)| e))
    {
        view_query::expressions(expr, &mut resolve)?;
    }
    Ok(())
}

pub(super) struct Filter {
    expression: Expr,
    outer: BTreeMap<(String, String), usize>,
}

// Only qualified references outside the inner namespace are outer probes.
// Keep the entire predicate intact, including OR, NULL tests and outer guards.
pub(super) fn extract(query: &mut Select) -> Result<Option<Filter>> {
    fn gather(
        expr: &Expr,
        sources: &[Source],
        outer: &mut BTreeMap<(String, String), usize>,
        depth: usize,
    ) -> Result<()> {
        if depth > 64 {
            return Err(limit("scalar predicate depth limit exceeded"));
        }
        let mut child = |e: &Expr| gather(e, sources, outer, depth + 1);
        match &expr.kind {
            ExprKind::Column(Some(q), name) if !sources.iter().any(|s| local(s, q)) => {
                outer
                    .entry((q.clone(), name.clone()))
                    .or_insert(expr.position);
                if outer.len() > 32 {
                    return Err(limit("scalar outer column limit exceeded"));
                }
            }
            ExprKind::Binary(_, a, b) | ExprKind::ScalarArray(_, a, b, _) => {
                child(a)?;
                child(b)?;
            }
            ExprKind::Not(inner)
            | ExprKind::Is(inner, ..)
            | ExprKind::Cast(inner, ..)
            | ExprKind::UnaryPlus(inner)
            | ExprKind::UnaryMinus(inner) => child(inner)?,
            ExprKind::Call(_, args)
            | ExprKind::Coalesce(args)
            | ExprKind::NullIf(args)
            | ExprKind::MinMax(_, args) => {
                for arg in args {
                    child(arg)?;
                }
            }
            ExprKind::In(inner, args, _) => {
                child(inner)?;
                for arg in args {
                    child(arg)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    let Some(expr) = &query.filter else {
        return Ok(None);
    };
    let mut outer = BTreeMap::new();
    gather(expr, &query.sources, &mut outer, 0)?;
    if outer.is_empty() {
        return Ok(None);
    }
    if query.distinct
        || !query.unions.is_empty()
        || !query.memberships.is_empty()
        || query.having.is_some()
        || !query.group_by.is_empty()
        || !query.order.is_empty()
        || query.offset.is_some()
        || query.limit.is_some()
        || !matches!(query.items.as_slice(), [Item::Expr(..)])
        || query.sources.len() > 2
        || !query
            .sources
            .iter()
            .all(|s| matches!(s, Source::Table(..) | Source::Only(..)))
    {
        return Err(SqlError::new(
            "0A000",
            "unsupported correlated scalar subquery shape",
        ));
    }
    Ok(Some(Filter {
        expression: query.filter.take().unwrap(),
        outer,
    }))
}

pub(super) fn bind_scalar(
    slot: usize,
    filter: Filter,
    inner: &PreparedSelect<'_>,
    alias: Option<String>,
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    binding: BindingContext,
) -> Result<Bound> {
    if !inner.aggregates.is_empty()
        || inner
            .plans
            .iter()
            .any(|p| !matches!(p.kind, SourceKind::Table(..)))
    {
        return Err(SqlError::new(
            "0A000",
            "correlated scalar subqueries require plain table scans",
        ));
    }
    let mut schema = inner
        .plans
        .iter()
        .flat_map(|p| p.columns.iter().cloned())
        .collect::<Vec<_>>();
    let local = (0..schema.len()).collect::<Vec<_>>();
    let mut probes = Vec::new();
    for ((qualifier, name), position) in filter.outer {
        let reference = Expr {
            kind: ExprKind::Column(Some(qualifier.clone()), name.clone()),
            position,
        };
        let bound = bind::bind_with_aliases(&reference, columns, aliases, binding)?;
        schema.push(Column {
            qualifier: Some(qualifier),
            name,
            ty: bound.ty,
        });
        probes.push(bound);
    }
    let filter = bind::boolean_expr(bind::bind_with_context(
        &filter.expression,
        &schema,
        BindingContext {
            visible_columns: Some(&local),
            ..binding
        },
    )?)?;
    let output = &inner.projections[0];
    if bind::volatile(output) || bind::volatile(&filter) {
        return Err(SqlError::new(
            "0A000",
            "volatile correlated scalar subqueries are unsupported",
        ));
    }
    Ok(Bound {
        kind: Kind::CorrelatedScalar(slot, probes, Box::new(filter)),
        ty: output.ty,
        label: alias.unwrap_or_else(|| output.label.clone()),
    })
}

pub(super) fn execute(
    plan: &PreparedSelect<'_>,
    predicate: &Bound,
    outer: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
    pairs: &AtomicUsize,
) -> Result<Value> {
    let mut value = None;
    let mut input = Vec::new();
    view_execution::scan(&plan.plans, None, parameters, context, &mut |row| {
        context.check_timeout()?;
        if pairs.fetch_add(1, Ordering::Relaxed) >= 1_000_000 {
            return Err(limit("correlated scalar row comparison limit exceeded"));
        }
        input.clear();
        input.extend_from_slice(row);
        input.extend_from_slice(outer);
        if bind::evaluate(predicate, &input, parameters, context)? == Value::Bool(true) {
            if value.is_some() {
                return Err(SqlError::new(
                    "21000",
                    "more than one row returned by a subquery used as an expression",
                ));
            }
            value = Some(bind::evaluate(
                &plan.projections[0],
                row,
                parameters,
                context,
            )?);
        }
        Ok(true)
    })?;
    Ok(value.unwrap_or(Value::Null))
}

pub(super) fn scalar_slot(item: &Item, slot: usize) -> bool {
    let Item::Expr(expr, _) = item else {
        return false;
    };
    // C collation preserves scalar dependencies of the conditional.
    let expr = match &expr.kind {
        ExprKind::Call(name, args) if name == "\0collate_c" && args.len() == 1 => &args[0],
        _ => expr,
    };
    let direct = |e: &Expr| matches!(e.kind,ExprKind::ScalarSelect(i) if i==slot);
    match &expr.kind {
        ExprKind::Case(branches, fallback, _) => {
            direct(fallback) || branches.iter().any(|(_, e)| direct(e))
        }
        _ => direct(expr),
    }
}

// Capture references as typed parameters for per-row scalar and EXISTS scans.
// Inner relations shadow outer names. Series arguments have no local row yet.
pub(super) fn outer_parameters(
    query: &mut Select,
    catalog: &Catalog,
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    binding: BindingContext,
    offset: usize,
    filter_scalar: bool,
) -> Result<Vec<(usize, Type)>> {
    let nested_pages = query.sources.iter().all(|s| {
        matches!(
            s,
            Source::Derived(_, _, crate::sql::parser::DerivedMode::Table, _)
        )
    }) && query.sources.iter().any(|s| {
        matches!(s,Source::Derived(inner,..)
            if inner.limit.is_some() || inner.offset.is_some())
    });
    if columns.is_empty()
        || !filter_scalar
            && !nested_pages
            && query.order.is_empty()
            && query.exists_keys != Some(0)
            && !query
                .sources
                .iter()
                .any(|s| matches!(s, Source::Series(..) | Source::PartitionOrdinal(..)))
        || !query.memberships.is_empty()
        || !query.unions.is_empty()
    {
        return Ok(vec![]);
    }
    let mut names = BTreeSet::new();
    let mut qualifiers = BTreeSet::new();
    for source in &query.sources {
        match source {
            Source::Derived(..) if nested_pages => continue,
            Source::PartitionOrdinal(name, _, alias, labels) => {
                let defaults: &[&str] = if name == "pg_partition_tree" {
                    &["relid", "parentrelid", "isleaf", "level", "ordinality"]
                } else {
                    &["relid", "ordinality"]
                };
                names.extend(labels.iter().cloned());
                names.extend(defaults.iter().skip(labels.len()).map(|s| s.to_string()));
                qualifiers.insert(alias.clone());
            }
            Source::Series(alias, _) => {
                names.insert(alias.clone());
                qualifiers.insert(alias.clone());
            }
            Source::Table(name, alias) | Source::Only(name, alias) => {
                let table = table_with_path(catalog, name, binding.search_path)?;
                names.extend(table.columns.iter().map(|c| c.name.clone()));
                qualifiers.insert(alias.as_ref().unwrap_or(&name.name).clone());
            }
            _ => return Ok(vec![]),
        }
    }
    fn walk(
        expr: &mut Expr,
        depth: usize,
        visit: &mut impl FnMut(&mut Expr) -> Result<()>,
    ) -> Result<()> {
        if depth > 64 {
            return Err(limit("series correlation depth limit exceeded"));
        }
        let mut child = |e: &mut Expr| walk(e, depth + 1, visit);
        match &mut expr.kind {
            ExprKind::Column(..) => visit(expr)?,
            ExprKind::Binary(_, a, b) | ExprKind::ScalarArray(_, a, b, _) => {
                child(a)?;
                child(b)?;
            }
            ExprKind::Cast(a, ..)
            | ExprKind::Is(a, ..)
            | ExprKind::UnaryMinus(a)
            | ExprKind::UnaryPlus(a)
            | ExprKind::Not(a) => child(a)?,
            ExprKind::Call(_, args) | ExprKind::RoutineCall(_, args) | ExprKind::Coalesce(args) => {
                for arg in args {
                    child(arg)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    let mut probes = Vec::new();
    let mut capture = |e: &mut Expr| -> Result<()> {
        let bound = bind::bind_with_aliases(e, columns, aliases, binding)?;
        let Kind::Column(index) = bound.kind else {
            return Err(SqlError::new("0A000", "expected a series column reference"));
        };
        if probes.len() >= 32 {
            return Err(limit("series outer column limit exceeded"));
        }
        probes.push((index, bound.ty));
        e.kind = ExprKind::Parameter(offset + probes.len(), Some(bound.ty));
        Ok(())
    };
    if nested_pages {
        // Non-lateral FROM subqueries cannot see sibling sources. A page
        // expression can still refer to an outer level when not shadowed.
        for source in &mut query.sources {
            let Source::Derived(inner, ..) = source else {
                unreachable!();
            };
            let [Source::Series(alias, _)] = inner.sources.as_slice() else {
                continue;
            };
            for expr in inner.offset.iter_mut().chain(&mut inner.limit) {
                walk(expr, 0, &mut |e| match &e.kind {
                    ExprKind::Column(Some(q), _) if q == alias => Ok(()),
                    ExprKind::Column(None, n) if n == alias => Ok(()),
                    _ => capture(e),
                })?;
            }
        }
        return Ok(probes);
    }
    for source in &mut query.sources {
        if let Source::Series(_, args) | Source::PartitionOrdinal(_, args, ..) = source {
            for arg in args {
                walk(arg, 0, &mut capture)?;
            }
        }
    }
    let mut outside = |e: &mut Expr| match &e.kind {
        ExprKind::Column(Some(q), _) if qualifiers.contains(q) => Ok(()),
        ExprKind::Column(None, n) if names.contains(n) => Ok(()),
        _ => capture(e),
    };
    for expr in query
        .filter
        .iter_mut()
        .chain(&mut query.offset)
        .chain(&mut query.limit)
    {
        walk(expr, 0, &mut outside)?;
    }
    for (expr, _) in &mut query.order {
        // An unqualified sort alias is visible only as a standalone
        // key, not as a variable inside a larger expression.
        if let ExprKind::Column(None, name) = &expr.kind
            && query
                .items
                .iter()
                .any(|item| matches!(item,Item::Expr(_,Some(alias)) if alias==name))
        {
            continue;
        }
        walk(expr, 0, &mut outside)?;
    }
    Ok(probes)
}
