mod cube;
pub(super) fn extract_cube(expressions: &mut Vec<Expr>) -> Result<bool> {
    let [
        Expr {
            kind: ExprKind::Call(name, args),
            ..
        },
    ] = expressions.as_mut_slice()
    else {
        return Ok(false);
    };
    if name != "cube" {
        return Ok(false);
    }
    if !(1..=3).contains(&args.len()) {
        return Err(SqlError::new("0A000", "CUBE requires one to three columns"));
    }
    *expressions = std::mem::take(args);
    Ok(true)
}

use super::super::parser::{Expr, ExprKind};
use super::*;
use std::collections::btree_map::Entry;

pub(super) fn bind(
    expressions: &[Expr],
    projections: &[Bound],
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    context: BindingContext,
) -> Result<Vec<Bound>> {
    let mut keys = Vec::new();
    for expr in expressions {
        let source = || bind::bind_with_aliases(expr, columns, aliases, context);
        let mut key = match &expr.kind {
            ExprKind::Literal(Value::Integer(n), Type::Int4) => {
                if *n <= 0 || *n as usize > projections.len() {
                    return Err(SqlError::new(
                        "42P10",
                        format!("GROUP BY position {n} is not in select list"),
                    )
                    .at(expr.position));
                }
                projections[*n as usize - 1].clone()
            }
            ExprKind::Literal(..) => {
                return Err(
                    SqlError::new("42601", "non-integer constant in GROUP BY").at(expr.position)
                );
            }
            // Unlike ORDER BY, a bare grouping name prefers an input column.
            ExprKind::Column(None, name) if !columns.iter().any(|c| c.name == *name) => {
                let mut matches = projections.iter().filter(|p| p.label == *name);
                if let Some(first) = matches.next() {
                    if matches.any(|p| p != first) {
                        return Err(SqlError::new(
                            "42702",
                            format!("GROUP BY \"{name}\" is ambiguous"),
                        )
                        .at(expr.position));
                    }
                    first.clone()
                } else {
                    source()?
                }
            }
            _ => source()?,
        };
        let mut referenced = BTreeSet::new();
        view_projection::columns_outside(&key, &[], &mut referenced);
        if referenced.iter().any(|&i| i >= columns.len()) {
            return Err(
                SqlError::new("42803", "aggregate functions are not allowed in GROUP BY")
                    .at(expr.position),
            );
        }
        if matches!(key.kind, Kind::RowNumber | Kind::Lag(_)) {
            return Err(
                SqlError::new("42P20", "window functions are not allowed in GROUP BY")
                    .at(expr.position),
            );
        }
        if bind::volatile(&key) {
            return Err(
                SqlError::new("0A000", "volatile grouping keys are not supported")
                    .at(expr.position),
            );
        }
        if key.ty == Type::Unknown {
            key = bind::coerce(key, Type::Text)?;
        }
        super::super::array_cast::require_concrete(key.ty)?;
        if matches!(key.ty, Type::PgNodeTree | Type::Cstring | Type::Json) {
            return Err(SqlError::new(
                "42883",
                format!(
                    "could not identify an equality operator for type {}",
                    key.ty.name()
                ),
            )
            .at(expr.position));
        }
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    Ok(keys)
}

// Each table occurrence owns a distinct range of source column ordinals.
fn dependent_columns(
    plan: &SourcePlan<'_>,
    start: usize,
    keys: &[Bound],
    allowed: &mut BTreeSet<usize>,
) {
    match &plan.kind {
        SourceKind::Table(table, _) => {
            let Some(pk) = &table.primary_key else {
                return;
            };
            if pk.columns.iter().all(|column| {
                keys.iter()
                    .any(|key| matches!(key.kind, Kind::Column(i) if i == start + column))
            }) {
                allowed.extend(start..start + plan.columns.len());
            }
        }
        SourceKind::Join(left, right, ..) => {
            dependent_columns(left, start, keys, allowed);
            dependent_columns(right, start + left.columns.len(), keys, allowed);
        }
        _ => {}
    }
}

pub(super) fn post_group<'a>(plans: &'a [SourcePlan<'_>]) -> Option<&'a table_function::Plan> {
    match &plans.last()?.kind {
        SourceKind::TableFunction(f) if f.after_group => Some(f),
        _ => None,
    }
}

pub(super) fn validate<'a>(
    keys: &[Bound],
    projections: impl Iterator<Item = (&'a Bound, Option<usize>)>,
    plans: &'a [SourcePlan<'_>],
    columns: &[Column],
) -> Result<()> {
    let mut allowed = BTreeSet::new();
    let mut start = 0;
    for plan in plans {
        dependent_columns(plan, start, keys, &mut allowed);
        start += plan.columns.len();
    }
    let mut used = BTreeSet::new();
    let targets = post_group(plans);
    if let Some(f) = targets {
        allowed.extend(start - f.target_widths.len()..start);
    }
    let arguments = targets
        .into_iter()
        .flat_map(|f| f.args.iter().map(|e| (e, None)));
    for (expr, position) in projections.chain(arguments) {
        used.clear();
        view_projection::columns_outside(expr, keys, &mut used);
        if let Some(column) = used
            .difference(&allowed)
            .find_map(|&index| columns.get(index))
        {
            let name = match &column.qualifier {
                Some(qualifier) => format!("{qualifier}.{}", column.name),
                None => column.name.clone(),
            };
            let mut error = SqlError::new(
                "42803",
                format!(
                    "column \"{name}\" must appear in the GROUP BY clause or be used in an aggregate function"
                ),
            );
            error.position = position;
            return Err(error);
        }
    }
    Ok(())
}

fn charge(bytes: usize, extra: usize) -> Result<usize> {
    bytes
        .checked_add(extra)
        .filter(|&n| n <= MAX_BYTES)
        .ok_or_else(|| limit("group memory limit exceeded"))
}

pub(super) fn scan(
    plan: &PreparedSelect<'_>,
    parameters: &[Value],
    context: EvaluationContext,
    visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
) -> Result<()> {
    if plan.cube {
        return cube::scan(plan, parameters, context, visit);
    }
    if let Some(merge) = merge_counts::Plan::build(plan, context.scans.hashjoin) {
        return merge.scan(plan, parameters, context, visit);
    }
    if let Some(count) = distinct_count::Plan::build(plan, context.scans.hashagg) {
        return count.scan(context, visit);
    }
    if let Some(workers) = parallel_group::workers(plan, context.scans.execution()) {
        return parallel_group::scan(plan, workers, parameters, context, visit);
    }
    if let Some(strategy) = sample_group::Plan::build(plan, context.scans.hashagg) {
        return strategy.scan(plan, parameters, context, visit);
    }
    let targets = post_group(&plan.plans);
    let inputs = &plan.plans[..plan.plans.len() - usize::from(targets.is_some())];
    let mut groups = BTreeMap::new();
    let mut bytes = 0;
    // The implicit group of an aggregate query exists even on empty input.
    if plan.group_by.is_empty() {
        let width: usize = inputs.iter().map(|p| p.columns.len()).sum();
        bytes = charge(bytes, width * std::mem::size_of::<Value>())?;
        groups.insert(
            Vec::new(),
            (vec![Value::Null; width], aggregate::State::default()),
        );
    }
    let mut scanned = 0;
    // A single ungrouped numeric reduction need not retain the source series.
    let streamed = match plan.plans.as_slice() {
        [
            SourcePlan {
                kind: SourceKind::Series(args),
                ..
            },
        ] if plan.group_by.is_empty()
            && !plan.aggregates.is_empty()
            && plan.aggregates.iter().all(aggregate::Plan::decimal) =>
        {
            Some(args)
        }
        _ => None,
    };
    // A derived UNION already enforces its own row and byte thresholds.
    // One aggregate state can consume that stream without building a product.
    let union = matches!(inputs,[SourcePlan{kind:SourceKind::Derived(inner,false),..}] if inner.union.is_some())
        && plan.group_by.is_empty()
        && !plan.aggregates.is_empty();
    let max = if streamed.is_some() || union {
        MAX_TABLE_ROWS
    } else {
        MAX_ROWS
    };
    let mut accumulate = |row: &[Value]| {
        scanned += 1;
        if scanned > max {
            return Err(limit("group input row limit exceeded"));
        }
        if let Some(filter) = &plan.filter {
            if bind::evaluate(filter, row, parameters, context)? != Value::Bool(true) {
                return Ok(true);
            }
        }
        let mut key = Vec::with_capacity(plan.group_by.len());
        let mut retained = bytes;
        for expression in &plan.group_by {
            let value = bind::evaluate(expression, row, parameters, context)?;
            retained = charge(retained, value.bytes())?;
            key.push(value);
        }
        // BTreeMap uses the same typed equality as DISTINCT, including NULL keys.
        let (_, totals) = match groups.entry(key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                for value in row {
                    retained = charge(retained, value.bytes())?;
                }
                bytes = retained;
                entry.insert((row.to_vec(), aggregate::State::default()))
            }
        };
        let previous = totals.bytes();
        totals.accumulate(&plan.aggregates, row, parameters, context)?;
        // Numeric cancellation can reduce the storage retained by a group.
        bytes = charge(bytes - previous, totals.bytes())?;
        Ok(true)
    };
    if let Some(args) = streamed {
        series::visit(args, &[], parameters, context, max, |n| {
            accumulate(&[n]).map(|_| ())
        })?;
    } else if let Some((table, bits)) = array_bitmap(plan, context)? {
        for (block, mut word) in bits.into_iter().enumerate() {
            while word != 0 {
                let pos = block * 64 + word.trailing_zeros() as usize;
                word &= word - 1;
                accumulate(&table.rows[pos])?;
            }
        }
    } else if let Some(scan) = brin::HeapAggregate::build(plan, context.scans) {
        scan.scan(context, &mut accumulate)?;
    } else {
        view_execution::scan(
            inputs,
            plan.filter.as_ref(),
            parameters,
            context,
            &mut accumulate,
        )?;
    }
    finish(plan, groups.into_values(), parameters, context, visit)
}

fn finish(
    plan: &PreparedSelect<'_>,
    groups: impl Iterator<Item = (Vec<Value>, aggregate::State)>,
    parameters: &[Value],
    context: EvaluationContext,
    visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
) -> Result<()> {
    let targets = post_group(&plan.plans);
    let mut generated = 0;
    for (mut row, totals) in groups {
        let start = row.len();
        // Reserve private slots before appending aggregate results. HAVING
        // can read the latter even when no targets will be generated.
        if let Some(f) = targets {
            row.resize(start + f.target_widths.len(), Value::Null);
        }
        totals.append(&plan.aggregates, &mut row)?;
        if let Some(f) = targets {
            if let Some(test) = &plan.having {
                if bind::evaluate(test, &row, parameters, context)? != Value::Bool(true) {
                    continue;
                }
            }
            for values in f.rows(&row, parameters, context)? {
                generated += 1;
                if generated > MAX_ROWS {
                    return Err(limit("projected group row limit exceeded"));
                }
                row[start..start + values.len()].clone_from_slice(&values);
                if !visit(&row)? {
                    return Ok(());
                }
            }
        } else if !visit(&row)? {
            break;
        }
    }
    Ok(())
}

// Feed heap-ordered bitmap candidates into the same aggregate transition
// code as a sequential scan. Accumulation rechecks every filter.
fn array_bitmap<'a>(
    plan: &'a PreparedSelect<'_>,
    context: EvaluationContext,
) -> Result<Option<(&'a Table, Vec<u64>)>> {
    let [
        SourcePlan {
            kind: SourceKind::Table(table, _),
            ..
        },
    ] = plan.plans.as_slice()
    else {
        return Ok(None);
    };
    let Some(filter) = &plan.filter else {
        return Ok(None);
    };
    if !context.scans.bitmapscan || (context.scans.seqscan && table.rows.len() < 1000) {
        return Ok(None);
    }
    let mut terms = vec![];
    table_plan::clauses(filter, &mut terms);
    let Some(gin) = table
        .gin_indexes
        .iter()
        .find(|gin| terms.iter().all(|term| gin.supports_array(term)))
    else {
        return Ok(None);
    };
    let mut bits = vec![0u64; table.rows.len().div_ceil(64)];
    gin.array_positions(&terms, context, &mut bits)?;
    Ok(Some((table, bits)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    #[test]
    fn grouping_charges_retained_keys_and_rows_before_limit() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE items (v bytea)", &mut catalog).unwrap();
        let bytes = (MAX_BYTES / 2 - 24) / 4;
        let input = |n| vec![vec![Value::Bytes(vec![0; n])]].into();
        catalog.tables.get_mut("items").unwrap().rows = input(bytes);
        let sql = "SELECT 1 FROM items GROUP BY v LIMIT 1";
        let one = run(sql, &mut catalog).unwrap();
        assert_eq!(one.rows, vec![vec![Value::Integer(1)]]);
        catalog.tables.get_mut("items").unwrap().rows = input(bytes + 1);
        let error = run(sql, &mut catalog).err().unwrap();
        assert_eq!(error.code, "54000");
        assert_eq!(error.message, "group memory limit exceeded");
    }

    #[test]
    fn grouping_rechecks_primary_key_dependencies_after_ddl() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE items (id int, name text)", &mut catalog).unwrap();
        run(
            "ALTER TABLE items ADD CONSTRAINT pk PRIMARY KEY (id)",
            &mut catalog,
        )
        .unwrap();
        run("INSERT INTO items VALUES (1,'abc')", &mut catalog).unwrap();
        let sql = "SELECT name FROM items GROUP BY id";
        let Statement::Select(select) = crate::sql::parser::parse(sql).unwrap() else {
            unreachable!()
        };
        let snapshot = catalog.snapshot_for_select(&select, MAX_BYTES).unwrap();
        run("ALTER TABLE items DROP CONSTRAINT pk", &mut catalog).unwrap();
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42803");
        let rows = prepare_select(select, snapshot.catalog())
            .unwrap()
            .execute()
            .unwrap()
            .rows;
        assert_eq!(rows, vec![vec![Value::Text("abc".into())]]);
    }
}
