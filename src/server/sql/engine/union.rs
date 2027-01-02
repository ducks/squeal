use super::super::{
    inference, order,
    parser::{ExprKind, SetOp},
};
use super::*;
use std::cmp::Ordering;

pub(super) struct Tail<'a> {
    pub(super) arms: Vec<(SetOp, PreparedSelect<'a>)>,
    order: Vec<(usize, bool)>,
    pub(super) offset: Option<Bound>,
    pub(super) count: Option<Bound>,
    with_ties: bool,
}

pub(super) fn prepare<'a>(
    mut select: Select,
    catalog: &'a Catalog,
    parameter_types: &[Type],
    inference: Option<std::sync::Arc<inference::Context>>,
    binding: BindingContext,
) -> Result<PreparedSelect<'a>> {
    let mut binding = binding.with_enums(catalog.enum_types());
    binding.routines = Some(&catalog.routines);
    let unions = std::mem::take(&mut select.unions);
    let order = std::mem::take(&mut select.order);
    let offset = select.offset.take();
    let count = select.limit.take();
    let with_ties = std::mem::take(&mut select.with_ties);
    let arm = |query| {
        prepare_select_arm(
            query,
            catalog,
            parameter_types,
            inference.clone(),
            binding,
            true,
        )
    };
    let positions = |query: &Select| {
        query
            .items
            .iter()
            .map_while(|item| match item {
                Item::Expr(expr, _) => Some(expr.position),
                Item::Star(_) => None,
                Item::RowNumber(_, position, _)
                | Item::Lag(_, _, position, _)
                | Item::ArraySelect(_, _, position)
                | Item::Subscripts(_, _, position) => Some(*position),
            })
            .collect::<Vec<_>>()
    };
    let first_positions = positions(&select);
    let mut first = arm(select)?;
    let mut arms: Vec<(SetOp, PreparedSelect<'a>)> = Vec::new();
    for (op, query) in unions {
        let name = match op {
            SetOp::Union(_) => "UNION",
            SetOp::Except { .. } => "EXCEPT",
        };
        let right_positions = positions(&query);
        let mut right = arm(query)?;
        if right.projections.len() != first.projections.len() {
            return Err(SqlError::new(
                "42601",
                format!("each {name} query must have the same number of columns"),
            ));
        }
        // Type resolution is pairwise. Two unknowns form text before the next arm.
        for (i, (left, next)) in first
            .projections
            .iter_mut()
            .zip(&mut right.projections)
            .enumerate()
        {
            let locations = [
                first_positions.get(i).copied().unwrap_or(1),
                right_positions.get(i).copied().unwrap_or(1),
            ];
            let (ty, mut coerced) =
                bind::common_type(vec![left.clone(), next.clone()], &locations, name, binding)?;
            if op != SetOp::Union(true) {
                super::super::array_cast::require_concrete(ty)?;
                if matches!(ty, Type::PgNodeTree | Type::Cstring | Type::Json) {
                    return Err(SqlError::new(
                        "42883",
                        format!(
                            "could not identify an equality operator for type {}",
                            ty.name()
                        ),
                    ));
                }
            }
            // Moving a lossy conversion ahead of DISTINCT could merge unequal rows.
            if (left.ty != ty
                && (first.distinct
                    || arms
                        .iter()
                        .any(|(prior, p)| *prior != SetOp::Union(true) || p.distinct)))
                || (next.ty != ty && right.distinct)
            {
                return Err(SqlError::new(
                    "0A000",
                    "UNION conversions following DISTINCT are not supported",
                ));
            }
            if ty != left.ty {
                for (_, previous) in &mut arms {
                    let p = &mut previous.projections[i];
                    *p = bind::coerce_with_context(p.clone(), ty, binding)?;
                }
            }
            *next = coerced.pop().unwrap();
            *left = coerced.pop().unwrap();
        }
        // The compound statement supplies a shared relation registry to all arms.
        right.relations = Default::default();
        arms.push((op, right));
    }

    let aliases = BTreeMap::new();
    // Even identical expressions in the first arm produce independent output columns.
    let outputs: Vec<_> = first
        .projections
        .iter()
        .enumerate()
        .map(|(i, expr)| Bound {
            kind: Kind::Column(i),
            ty: expr.ty,
            label: expr.label.clone(),
        })
        .collect();
    let mut keys = Vec::new();
    for (expr, descending) in order {
        if !matches!(&expr.kind, ExprKind::Column(..) | ExprKind::Literal(..)) {
            return Err(
                SqlError::new("0A000", "invalid UNION/INTERSECT/EXCEPT ORDER BY clause")
                    .at(expr.position),
            );
        }
        let order::Key::Output(index) = order::bind(&expr, &outputs, &[], &aliases, binding)?
        else {
            return Err(SqlError::new(
                "0A000",
                "UNION ordering requires a result column",
            ));
        };
        keys.push((index, descending));
    }
    let mut offset = offset
        .as_ref()
        .map(|e| bind::pagination_with_aliases(e, &[], "OFFSET", &aliases, binding))
        .transpose()?;
    let mut count = count
        .as_ref()
        .map(|e| bind::pagination_with_aliases(e, &[], "LIMIT", &aliases, binding))
        .transpose()?;
    if let Some(context) = inference {
        // All arms share one inference context. A later arm may supply a parameter's type.
        for bound in offset.iter_mut().chain(count.iter_mut()) {
            inference::finish(bound)?;
        }
        let types = context.resolved_types()?;
        for plan in std::iter::once(&mut first).chain(arms.iter_mut().map(|(_, plan)| plan)) {
            finish_nested_inference(plan)?;
            plan.parameter_types.clone_from(&types);
            view_execution::inherit_parameters(plan);
        }
    }
    first.union = Some(Box::new(Tail {
        arms,
        order: keys,
        with_ties,
        offset,
        count,
    }));
    Ok(first)
}

impl Tail<'_> {
    pub(super) fn visit(
        &self,
        first: &PreparedSelect<'_>,
        parameters: &[Value],
        context: EvaluationContext,
        consume: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let relations = context.relations.unwrap_or(&first.relations);
        let context = context.with_relations(relations);
        let offset = page_count(self.offset.as_ref(), "OFFSET", parameters, context)?.unwrap_or(0);
        let count =
            page_count(self.count.as_ref(), "LIMIT", parameters, context)?.unwrap_or(u64::MAX);
        if count == 0 {
            return Ok(());
        }
        let stream =
            self.order.is_empty() && self.arms.iter().all(|(op, _)| *op == SetOp::Union(true));
        let max_input = if stream { MAX_TABLE_ROWS } else { MAX_ROWS };
        let mut rows = Vec::new();
        let mut seen = 0u64;
        let mut bytes = relations.bytes();
        let mut done = false;
        for (op, arm) in std::iter::once((SetOp::Union(true), first))
            .chain(self.arms.iter().map(|(op, arm)| (*op, arm)))
        {
            let split = rows.len();
            let mut input = |row: &[Value]| {
                seen += 1;
                bytes += row.iter().map(Value::bytes).sum::<usize>();
                if seen > max_input as u64 || bytes > MAX_BYTES {
                    return Err(limit("UNION input limit exceeded"));
                }
                if stream {
                    if seen > offset {
                        done = !consume(row)? || seen - offset == count;
                    }
                } else {
                    rows.push(row.to_vec());
                }
                Ok(!done)
            };
            if stream && let Some(table) = identity_table(arm) {
                for row in table.rows.iter() {
                    context.check_timeout()?;
                    if !input(row)? {
                        break;
                    }
                }
            } else {
                arm.visit_single(parameters, context, &mut input)?;
            }
            if done {
                return Ok(());
            }
            match op {
                SetOp::Union(true) => {}
                SetOp::Union(false) => {
                    rows.sort_unstable();
                    rows.dedup();
                }
                SetOp::Except { all } => subtract(&mut rows, split, all),
            }
        }
        if !self.order.is_empty() {
            rows.sort_by(|a, b| {
                for &(index, descending) in &self.order {
                    let cmp = order::compare(&a[index], &b[index]);
                    if !cmp.is_eq() {
                        return if descending { cmp.reverse() } else { cmp };
                    }
                }
                Ordering::Equal
            });
        }
        let start = offset.min(rows.len() as u64) as usize;
        let length = count.min((rows.len() - start) as u64) as usize;
        let end = page_end(&rows, start, length, self.with_ties, |a, b| {
            self.order
                .iter()
                .all(|&(i, _)| order::compare(&a[i], &b[i]).is_eq())
        });
        for row in &rows[start..end] {
            if !consume(row)? {
                break;
            }
        }
        Ok(())
    }
}

// Set operations compare whole rows with NULLs equal. A sorted merge works
// without a hash operator for the subtype and consumes one right-hand row
// per match for EXCEPT ALL.
fn subtract(rows: &mut Vec<Vec<Value>>, split: usize, all: bool) {
    let mut right = rows.split_off(split);
    rows.sort_unstable();
    right.sort_unstable();
    if !all {
        rows.dedup();
    }
    let mut remaining = right.iter().peekable();
    rows.retain(|left| {
        while remaining.peek().is_some_and(|v| *v < left) {
            remaining.next();
        }
        if remaining.peek() == Some(&left) {
            remaining.next();
            false
        } else {
            true
        }
    });
}

// An unordered UNION ALL can consume a heap's own row image when every
// field is forwarded in storage order. Coerced columns need the ordinary
// projection path, including type resolution across the union arms.
pub(super) fn identity_table<'a>(plan: &PreparedSelect<'a>) -> Option<&'a Table> {
    let [
        SourcePlan {
            kind: SourceKind::Table(table, _),
            ..
        },
    ] = plan.plans.as_slice()
    else {
        return None;
    };
    (table.rows.len() > MAX_ROWS
        && plan.filter.is_none()
        && plan.aggregates.is_empty()
        && plan.group_by.is_empty()
        && plan.having.is_none()
        && plan.order.is_empty()
        && plan.offset.is_none()
        && plan.count.is_none()
        && plan.window.is_none()
        && !plan.distinct
        && plan.distinct_on.is_none()
        && plan.memberships.is_empty()
        && table.columns.len() == plan.projections.len()
        && plan
            .projections
            .iter()
            .enumerate()
            .all(|(i, e)| matches!(e.kind,Kind::Column(j) if j==i && e.ty==table.columns[i].ty)))
    .then_some(*table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{parser, run};

    fn select(sql: &str) -> Select {
        let Statement::Select(query) = parser::parse(sql).unwrap() else {
            panic!("expected SELECT");
        };
        query
    }

    #[test]
    fn union_snapshot_preserves_both_arms_and_deduplicates_sources() {
        let mut catalog = Catalog::default();
        for sql in [
            "CREATE TABLE a (id int)",
            "CREATE TABLE b (id int)",
            "INSERT INTO a VALUES (1)",
            "INSERT INTO b VALUES (2)",
        ] {
            run(sql, &mut catalog).unwrap();
        }
        let sql = "SELECT id FROM a UNION ALL SELECT id FROM b ORDER BY 1";
        let query = select(sql);
        let snapshot = catalog.snapshot_for_select(&query, MAX_BYTES).unwrap();
        let budget = snapshot.payload_bytes();
        assert!(catalog.snapshot_for_select(&query, budget - 1).is_err());
        assert!(
            catalog
                .snapshot_for_select(
                    &select(
                        "SELECT id FROM a UNION SELECT id FROM b UNION SELECT id FROM public.b"
                    ),
                    budget
                )
                .is_ok()
        );
        run("DROP TABLE b", &mut catalog).unwrap();
        let rows = prepare_select(query, snapshot.catalog())
            .unwrap()
            .execute()
            .unwrap()
            .rows;
        assert_eq!(rows, [vec![Value::Integer(1)], vec![Value::Integer(2)]]);
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42P01");
    }

    #[test]
    fn union_distinct_charges_inputs_and_all_stops_at_limit() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE t (id int)", &mut catalog).unwrap();
        let values = vec!["(1)"; 100].join(",");
        run(&format!("INSERT INTO t VALUES {values}"), &mut catalog).unwrap();
        let left = "SELECT a.id FROM t a, t b";
        let err = run(&format!("{left} UNION SELECT 1 LIMIT 1"), &mut catalog)
            .err()
            .unwrap();
        assert_eq!(err.code, "54000");
        let output = run(&format!("{left} UNION ALL SELECT 1 LIMIT 1"), &mut catalog).unwrap();
        assert_eq!(output.rows, [vec![Value::Integer(1)]]);
        assert_eq!(
            parser::parse(&vec!["SELECT 1"; 17].join(" UNION ALL "))
                .unwrap_err()
                .code,
            "54000"
        );
        let view = run(
            "CREATE VIEW both_rows AS SELECT 1 AS a UNION SELECT 2",
            &mut catalog,
        );
        view.unwrap();
        let rows = run("SELECT a FROM both_rows ORDER BY a", &mut catalog)
            .unwrap()
            .rows;
        assert_eq!(rows, [vec![Value::Integer(1)], vec![Value::Integer(2)]]);
    }
}
