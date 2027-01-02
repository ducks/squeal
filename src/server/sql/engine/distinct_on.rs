use super::*;
use crate::sql::{
    order::{self, Key},
    regclass::quote,
    settings::ScanSettings,
};
use std::cmp::Ordering;

#[derive(Clone, Copy)]
pub(super) struct Keys {
    width: usize,
    requested: usize,
}

impl Keys {
    // With no explicit ORDER BY PostgreSQL expands before selecting
    // representatives. Otherwise only keys using the set force expansion.
    pub(super) fn expanded(
        &self,
        order: &[(Key, bool)],
        projections: &[Bound],
        first: usize,
    ) -> bool {
        if self.requested == 0 {
            return true;
        }
        let mut slots = BTreeSet::new();
        for (key, _) in order {
            let e = match key {
                Key::Output(i) => &projections[*i],
                Key::Expression(e) => e,
            };
            view_projection::columns_outside(e, &[], &mut slots);
        }
        slots.range(first..).next().is_some()
    }
}

pub(super) fn bind(
    expressions: &[Expr],
    order: &mut Vec<(Key, bool)>,
    projections: &[Bound],
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    context: BindingContext,
) -> Result<Option<Keys>> {
    if expressions.is_empty() {
        return Ok(None);
    }
    let mut keys = Vec::new();
    for expr in expressions {
        let key = order::bind(expr, projections, columns, aliases, context)?;
        if !keys.iter().any(|(k, _)| k == &key) {
            keys.push((key, expr.position));
        }
    }
    // Repeated sort keys are redundant, including a later reverse direction.
    let mut unique = Vec::new();
    for (key, desc) in order.drain(..) {
        if !unique.iter().any(|(k, _)| *k == key) {
            unique.push((key, desc));
        }
    }
    *order = unique;
    let width = keys.len();
    let requested = order.len();
    for (key, _) in order.iter() {
        let Some(i) = keys.iter().position(|(k, _)| k == key) else {
            break;
        };
        keys.remove(i);
    }
    if let Some((_, position)) = keys.first().filter(|_| requested > width - keys.len()) {
        return Err(SqlError::new(
            "42P10",
            "SELECT DISTINCT ON expressions must match initial ORDER BY expressions",
        )
        .at(*position));
    }
    order.extend(keys.into_iter().map(|(k, _)| (k, false)));
    Ok(Some(Keys { width, requested }))
}

fn expression<'a>(
    query: &'a PreparedSelect<'_>,
    order: &'a [(Key, bool)],
    index: usize,
) -> &'a Bound {
    match &order[index].0 {
        Key::Expression(e) => e,
        Key::Output(i) => &query.projections[*i],
    }
}

fn column(query: &PreparedSelect<'_>, order: &[(Key, bool)], index: usize) -> Option<usize> {
    match expression(query, order, index).kind {
        Kind::Column(n) => Some(n),
        _ => None,
    }
}

/// Complete the requested ordering with every remaining output. This gives
/// ordinary DISTINCT a grouping prefix containing the entire projected row.
pub(super) fn plain_order(query: &PreparedSelect<'_>, scans: ScanSettings) -> Vec<(Key, bool)> {
    if !query.distinct
        || scans.hashagg
        || query.distinct_on.is_some()
        || query.filter.is_some()
        || query.window.is_some()
        || query.having.is_some()
        || !query.aggregates.is_empty()
        || !query.group_by.is_empty()
        || query.union.is_some()
        || query.offset.is_some()
        || query.projections.len() < 2
        || !query
            .projections
            .iter()
            .all(|e| matches!(e.kind, Kind::Column(_)))
    {
        return vec![];
    }
    let mut order = Vec::new();
    for (key, desc) in &query.order {
        let Key::Output(i) = key else { return vec![] };
        if *desc || order.iter().any(|(k, _)| k == key) {
            return vec![];
        }
        order.push((Key::Output(*i), false));
    }
    for i in 0..query.projections.len() {
        if !order.iter().any(|(k, _)| *k == Key::Output(i)) {
            order.push((Key::Output(i), false));
        }
    }
    order
}

struct Source<'a> {
    table: &'a Table,
    name: &'a str,
    alias: Option<&'a str>,
    input: Vec<usize>,
    index: Option<&'a ordered_index::Definition>,
    covering: bool,
}

impl<'a> Source<'a> {
    fn get(query: &'a PreparedSelect<'_>) -> Option<Self> {
        let [plan] = query.plans.as_slice() else {
            return None;
        };
        let (plan, alias, input) = match &plan.kind {
            SourceKind::Table(..) => (plan, None, vec![]),
            SourceKind::Derived(inner, false)
                if !inner.distinct
                    && inner.filter.is_none()
                    && inner.count.is_none()
                    && inner.offset.is_none()
                    && inner.aggregates.is_empty()
                    && inner.group_by.is_empty()
                    && inner.having.is_none()
                    && inner.union.is_none()
                    && inner.memberships.is_empty()
                    && inner.window.is_none() =>
            {
                let [base] = inner.plans.as_slice() else {
                    return None;
                };
                if base.columns.len() != inner.projections.len()
                    || !inner
                        .projections
                        .iter()
                        .enumerate()
                        .all(|(i, e)| matches!(e.kind,Kind::Column(n) if n==i))
                {
                    return None;
                }
                let input = (0..inner.order.len())
                    .map(|i| {
                        if inner.order[i].1 {
                            None
                        } else {
                            column(inner, &inner.order, i)
                        }
                    })
                    .collect::<Option<Vec<_>>>()?;
                (
                    base,
                    Some(plan.columns.first()?.qualifier.as_deref()?),
                    input,
                )
            }
            _ => return None,
        };
        let SourceKind::Table(table, name) = &plan.kind else {
            return None;
        };
        Some(Self {
            table,
            name,
            alias,
            input,
            index: None,
            covering: false,
        })
    }
}

pub(super) struct Plan<'a> {
    query: &'a PreparedSelect<'a>,
    pub(super) order: &'a [(Key, bool)],
    keys: Keys,
    source: Option<Source<'a>>,
    sort: Vec<usize>,
    presorted: usize,
    limit: bool,
    resort: bool,
    workers: usize,
}

impl<'a> Plan<'a> {
    pub(super) fn choose(
        query: &'a PreparedSelect<'a>,
        scans: ScanSettings,
        plain: &'a [(Key, bool)],
    ) -> Option<Self> {
        if let Some(keys) = query.distinct_on {
            return Some(Self::build(query, keys, scans, &query.order));
        }
        if plain.is_empty() {
            return None;
        }
        let keys = Keys {
            width: plain.len(),
            requested: query.order.len(),
        };
        let mut plan = Self::build(query, keys, scans, plain);
        let source = plan.source.as_ref()?;
        if query.count.is_some() {
            // Workers and the leader read adjacent ranges. Require the
            // whole index key to be projected so local equality is exact.
            if !source.covering
                || source.alias.is_some()
                || plan.resort
                || plan.presorted != keys.width
                || source.index?.columns.len() != keys.width
                || scans.gather_workers == 0
                || scans.min_index_blocks != 0
                || scans.min_table_blocks != 0
                || f64::from_bits(scans.setup_cost) != 0.0
                || f64::from_bits(scans.tuple_cost) != 0.0
                || !(2..=MAX_ROWS).contains(&source.table.rows.len())
            {
                return None;
            }
            // Estimate packed B-tree leaf space using six-byte row
            // pointers and one aligned header and key per posting list.
            let index = source.index?;
            let values = source.table.rows.integer_keys(index);
            let groups = values
                .chunks_exact(keys.width)
                .zip(values.chunks_exact(keys.width).skip(1))
                .filter(|(a, b)| a != b)
                .count()
                + 1;
            let bytes = index.positions.len() * 6 + groups * (16 + keys.width * 8);
            let leaves = bytes.div_ceil(8192 * 9 / 10);
            let pages = leaves + 1 + usize::from(leaves > 1);
            plan.workers = (1 + pages.ilog(3) as usize)
                .min(usize::from(scans.gather_workers))
                .min(8)
                .min(index.positions.len() - 1);
            return Some(plan);
        }
        let heap_prefix = !scans.seqscan
            && source.alias.is_none()
            && source.index.is_some()
            && query
                .projections
                .iter()
                .all(|expr| matches!(expr.ty, Type::Int2 | Type::Int4 | Type::Int8));
        (plan.presorted > 0 && (source.covering || heap_prefix)).then_some(plan)
    }
    fn build(
        query: &'a PreparedSelect<'a>,
        keys: Keys,
        scans: ScanSettings,
        order: &'a [(Key, bool)],
    ) -> Self {
        let mut source = Source::get(query);
        let fixed = match query.filter.as_ref().map(|f| &f.kind) {
            Some(Kind::Binary(op, a, b))
                if op == "="
                    && matches!(a.kind, Kind::Column(_))
                    && matches!(b.kind, Kind::Literal(Value::Integer(_)))
                    && matches!(a.ty, Type::Int2 | Type::Int4 | Type::Int8) =>
            {
                Some(a.as_ref())
            }
            _ => None,
        };
        let limit = keys.width == 1 && fixed.is_some_and(|e| e == expression(query, order, 0));
        let mut sort: Vec<_> = (usize::from(limit)..order.len()).collect();
        let mut presorted = 0;
        let mut resort = false;
        if let Some(src) = source.as_mut() {
            // Reorder only the grouping prefix. Keys outside it decide which
            // row wins, and must keep their relative order and direction.
            let mut inputs = src.input.clone();
            if scans.indexscan
                && (!scans.seqscan || src.table.estimated_rows.is_none_or(|n| n >= 128))
            {
                for index in &src.table.ordered_indexes {
                    if index.order.is_some()
                        || index.expressions.is_some()
                        || index.predicate.is_some()
                    {
                        continue;
                    }
                    let usable = if !inputs.is_empty() {
                        index.columns.starts_with(&inputs)
                    } else if limit {
                        !sort.is_empty()
                            && sort.iter().enumerate().all(|(j, &i)| {
                                !order[i].1
                                    && column(query, order, i) == index.columns.get(j).copied()
                                    && j < index.columns.len()
                            })
                    } else {
                        let prefix = index.columns.len().min(keys.width);
                        // When a full ordering is unavailable, an ordinary
                        // DISTINCT can still sort within equal prefix runs.
                        (prefix == keys.width
                            || (!scans.seqscan && query.distinct_on.is_none() && prefix > 0))
                            && index.columns[..prefix].iter().all(|&slot| {
                                (0..keys.width)
                                    .any(|i| !order[i].1 && column(query, order, i) == Some(slot))
                            })
                    };
                    if !usable {
                        continue;
                    }
                    src.index = Some(index);
                    if inputs.is_empty() {
                        inputs = index.columns.to_vec();
                    }
                    let integer_keys = index.columns.iter().all(|&slot| {
                        matches!(
                            src.table.columns[slot].ty,
                            Type::Int2 | Type::Int4 | Type::Int8
                        )
                    });
                    let mut used = query
                        .projections
                        .iter()
                        .chain((0..order.len()).map(|i| expression(query, order, i)));
                    src.covering=scans.indexonlyscan && query.filter.is_none() && index.columns.len()<=8 && integer_keys &&
                        used.all(|expr|matches!(expr.kind,Kind::Column(slot) if index.columns.contains(&slot)));
                    break;
                }
            }
            for slot in inputs {
                let end = if limit || presorted >= keys.width {
                    presorted + 1
                } else {
                    keys.width
                };
                let Some(i) = (presorted..end.min(sort.len()))
                    .find(|&i| !order[sort[i]].1 && column(query, order, sort[i]) == Some(slot))
                else {
                    break;
                };
                sort[presorted..=i].rotate_right(1);
                presorted += 1;
            }
            resort = !limit
                && sort
                    .iter()
                    .take(keys.requested)
                    .enumerate()
                    .any(|(i, k)| i != *k);
        }
        Self {
            query,
            order,
            keys,
            source,
            sort,
            presorted,
            limit,
            resort,
            workers: 0,
        }
    }

    pub(super) fn stop_after_first(&self) -> bool {
        self.limit && self.sort.len() == self.presorted
    }

    fn deferred(&self) -> Option<&table_function::Plan> {
        let (last, inputs) = self.query.plans.split_last()?;
        let SourceKind::TableFunction(f) = &last.kind else {
            return None;
        };
        let width = inputs.iter().map(|p| p.columns.len()).sum();
        (!f.target_widths.is_empty()
            && !self
                .keys
                .expanded(self.order, &self.query.projections, width))
        .then_some(f)
    }

    fn scan_representatives(
        &self,
        f: &table_function::Plan,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let inputs = &self.query.plans[..self.query.plans.len() - 1];
        let mut rows = Vec::new();
        let mut bytes = 0;
        let keys = (0..self.order.len())
            .map(|i| expression(self.query, self.order, i))
            .collect::<Vec<_>>();
        if keys.iter().any(|key| bind::volatile(key))
            || f.input_filter.as_ref().is_some_and(bind::volatile)
        {
            return Err(SqlError::new(
                "0A000",
                "volatile DISTINCT ON inputs with deferred sets are unsupported",
            ));
        }
        view_execution::scan(inputs, None, parameters, context, &mut |row| {
            if let Some(filter) = &f.input_filter {
                if bind::evaluate(filter, row, parameters, context)? != Value::Bool(true) {
                    return Ok(true);
                }
            }
            let values = keys
                .iter()
                .map(|key| bind::evaluate(key, row, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            bytes = write::budget(bytes, row.iter().chain(&values).map(Value::bytes).sum())?;
            if rows.len() >= MAX_ROWS {
                return Err(limit("distinct input row limit exceeded"));
            }
            rows.push((values, row.to_vec()));
            Ok(true)
        })?;
        order::partition_sort(&mut rows, |a, b| self.compare(&a.0, &b.0, 0..keys.len()));
        rows.dedup_by(|a, b| a.0[..self.keys.width] == b.0[..self.keys.width]);
        let inputs = rows.into_iter().map(|(_, input)| input).collect::<Vec<_>>();
        f.visit(&inputs, None, parameters, context, &mut |row| visit(&row))
    }

    pub(super) fn scan(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        if let Some(f) = self.deferred() {
            return self.scan_representatives(f, parameters, context, visit);
        }
        if let Some(Source {
            table,
            index: Some(index),
            covering,
            ..
        }) = &self.source
        {
            if *covering {
                let keys = table.rows.integer_keys(index);
                let mut row = vec![Value::Null; table.columns.len()];
                let width = index.columns.len();
                let mut emit = |values: &[Option<i64>]| {
                    for (&column, &value) in index.columns.iter().zip(values) {
                        row[column] = value.map_or(Value::Null, Value::Integer);
                    }
                    visit(&row)
                };
                if self.workers > 0 {
                    let chunk = (keys.len() / width).div_ceil(self.workers + 1) * width;
                    let partial = |part: &[Option<i64>]| -> Result<Vec<usize>> {
                        let mut keep = Vec::new();
                        let mut previous = None;
                        for (i, key) in part.chunks_exact(width).enumerate() {
                            context.check_timeout()?;
                            if previous != Some(key) {
                                keep.push(i * width);
                                previous = Some(key);
                            }
                        }
                        Ok(keep)
                    };
                    let groups = std::thread::scope(|scope| -> Result<_> {
                        let (head, tail) = keys.split_at(chunk);
                        let mut workers = Vec::new();
                        for part in tail.chunks(chunk) {
                            workers.push(
                                std::thread::Builder::new()
                                    .spawn_scoped(scope, move || partial(part))
                                    .map_err(|_| limit("could not start parallel worker"))?,
                            );
                        }
                        let mut groups = vec![partial(head)?];
                        for worker in workers {
                            groups.push(
                                worker
                                    .join()
                                    .map_err(|_| limit("parallel worker failed"))??,
                            );
                        }
                        Ok(groups)
                    })?;
                    // Contiguous ranges are already globally ordered. The
                    // final Unique step also handles a tie at the boundary.
                    for (part, positions) in keys.chunks(chunk).zip(groups) {
                        for i in positions {
                            if !emit(&part[i..i + width])? {
                                return Ok(());
                            }
                        }
                    }
                } else {
                    for values in keys.chunks_exact(width) {
                        if !emit(values)? {
                            break;
                        }
                    }
                }
            } else {
                for &pos in &index.positions {
                    if !visit(&table.rows[pos])? {
                        break;
                    }
                }
            }
            return Ok(());
        }
        view_execution::scan(
            &self.query.plans,
            self.query.filter.as_ref(),
            parameters,
            context,
            visit,
        )
    }

    fn compare(&self, a: &[Value], b: &[Value], keys: impl Iterator<Item = usize>) -> Ordering {
        for i in keys {
            let cmp = order::compare(&a[i], &b[i]);
            if cmp != Ordering::Equal {
                return if self.order[i].1 { cmp.reverse() } else { cmp };
            }
        }
        Ordering::Equal
    }

    pub(super) fn finish(&self, rows: &mut Vec<materialized_select::Row>) {
        if self.deferred().is_some() {
            return;
        }
        if self.presorted < self.sort.len() {
            let (prefix, rest) = self.sort.split_at(self.presorted);
            for run in rows.chunk_by_mut(|a, b| prefix.iter().all(|&i| a.1[i] == b.1[i])) {
                if self.query.plans.last().is_some_and(|p| matches!(&p.kind,SourceKind::TableFunction(f) if !f.target_widths.is_empty())) {
                    order::partition_sort(run,|a,b|self.compare(&a.1,&b.1,rest.iter().copied()));
                }else{
                    run.sort_by(|a, b| self.compare(&a.1, &b.1, rest.iter().copied()));
                }
            }
        }
        if self.limit {
            rows.truncate(1);
            return;
        }
        rows.dedup_by(|a, b| a.1[..self.keys.width] == b.1[..self.keys.width]);
        if self.resort {
            rows.sort_by(|a, b| self.compare(&a.1, &b.1, 0..self.keys.requested));
        }
    }

    pub(super) fn explain(&self) -> Result<Output> {
        use explain::{detail, node, unsupported};
        let src = self.source.as_ref().ok_or_else(unsupported)?;
        if (self.query.count.is_some() && self.workers == 0) || self.query.offset.is_some() {
            return Err(unsupported());
        }
        let mut lines = vec![];
        let mut depth = 0;
        if self.workers > 0 {
            node(&mut lines, depth, "Limit");
            node(&mut lines, depth + 1, "Unique");
            node(&mut lines, depth + 2, "Gather Merge");
            detail(
                &mut lines,
                depth + 2,
                "Workers Planned",
                &self.workers.to_string(),
            );
            depth += 3;
        }
        let keys = |ids: &[usize]| -> Result<String> {
            ids.iter()
                .map(|&i| {
                    let mut name = explain::expression(
                        expression(self.query, self.order, i),
                        &self.query.plans,
                        src.alias.is_some(),
                    )?;
                    if let Some(alias) = src
                        .alias
                        .filter(|_| column(self.query, self.order, i).is_some())
                    {
                        name = format!("{}.{name}", quote(alias));
                    }
                    if self.order[i].1 {
                        name.push_str(" DESC");
                    }
                    Ok(name)
                })
                .collect::<Result<Vec<_>>>()
                .map(|keys| keys.join(", "))
        };
        if self.resort {
            node(&mut lines, depth, "Sort");
            detail(
                &mut lines,
                depth,
                "Sort Key",
                &keys(&(0..self.keys.requested).collect::<Vec<_>>())?,
            );
            depth += 1;
        }
        node(
            &mut lines,
            depth,
            if self.limit { "Limit" } else { "Unique" },
        );
        depth += 1;
        if self.presorted < self.sort.len() {
            node(
                &mut lines,
                depth,
                if self.presorted == 0 {
                    "Sort"
                } else {
                    "Incremental Sort"
                },
            );
            detail(&mut lines, depth, "Sort Key", &keys(&self.sort)?);
            if self.presorted > 0 {
                detail(
                    &mut lines,
                    depth,
                    "Presorted Key",
                    &keys(&self.sort[..self.presorted])?,
                );
            }
            depth += 1;
        }
        if let Some(alias) = src.alias {
            node(
                &mut lines,
                depth,
                &format!("Subquery Scan on {}", quote(alias)),
            );
            depth += 1;
            if src.index.is_none() && !src.input.is_empty() {
                node(&mut lines, depth, "Sort");
                let key = src
                    .input
                    .iter()
                    .map(|&i| format!("{}.{}", quote(src.name), quote(&src.table.columns[i].name)))
                    .collect::<Vec<_>>()
                    .join(", ");
                detail(&mut lines, depth, "Sort Key", &key);
                depth += 1;
            }
        }
        let access = if let Some(index) = src.index {
            let kind = if self.workers > 0 {
                "Parallel Index Only Scan"
            } else if src.covering {
                "Index Only Scan"
            } else {
                "Index Scan"
            };
            format!("{kind} using {}", quote(&index.name))
        } else {
            "Seq Scan".into()
        };
        node(
            &mut lines,
            depth,
            &format!("{access} on {}", quote(src.name)),
        );
        if let Some(f) = &self.query.filter {
            detail(
                &mut lines,
                depth,
                "Filter",
                &explain::expression(f, &self.query.plans, false)?,
            );
        }
        Ok(explain::output(lines))
    }
}
