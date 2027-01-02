use super::super::{
    array::{self, Array, Dimension, Element},
    parser::ExprKind,
};
use super::*;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

// Turn a single equality correlation into a two-column scan. The second
// column groups values by key once per execution, in inner scan order.
pub(super) fn decorrelate(query: &mut Select) -> Result<Expr> {
    let unsupported = || {
        SqlError::new(
            "0A000",
            "ARRAY subquery requires one column and a qualified equality correlation",
        )
    };
    let [Source::Table(name, alias)] = query.sources.as_slice() else {
        return Err(unsupported());
    };
    if query.distinct
        || !query.unions.is_empty()
        || !query.memberships.is_empty()
        || query.having.is_some()
        || !query.group_by.is_empty()
        || !query.order.is_empty()
        || query.offset.is_some()
        || query.limit.is_some()
        || !matches!(
            query.items.as_slice(),
            [Item::Expr(
                Expr {
                    kind: ExprKind::Column(..),
                    ..
                },
                _
            )]
        )
    {
        return Err(unsupported());
    }
    let qualifier = alias.as_ref().unwrap_or(&name.name);
    let ExprKind::Binary(op, left, right) = query.filter.take().ok_or_else(unsupported)?.kind
    else {
        return Err(unsupported());
    };
    let (ExprKind::Column(Some(a), _), ExprKind::Column(Some(b), _)) = (&left.kind, &right.kind)
    else {
        return Err(unsupported());
    };
    if op != "=" || a == b || (a != qualifier && b != qualifier) {
        return Err(unsupported());
    }
    let (inner, outer) = if a == qualifier {
        (left, right)
    } else {
        (right, left)
    };
    query.items.push(Item::Expr(*inner, None));
    Ok(*outer)
}

// Group the inner aggregate by its equality key. Missing matches and NULL
// keys return SQL NULL, the result of JSON_AGG on an empty input.
pub(super) fn group_json(query: &mut Select) -> Result<Option<Expr>> {
    fn local(source: &Source, qualifier: &str) -> bool {
        match source {
            Source::Table(name, alias) | Source::Only(name, alias) => {
                alias.as_ref().unwrap_or(&name.name) == qualifier
            }
            Source::Join(left, right, ..) | Source::Using(left, right, ..) => {
                local(left, qualifier) || local(right, qualifier)
            }
            Source::Derived(_, Some(name), ..) => name == qualifier,
            _ => false,
        }
    }
    if !matches!(query.items.as_slice(),
        [Item::Expr(Expr { kind: ExprKind::Call(name, _), .. }, _)] if name == "json_agg"
    ) {
        return Ok(None);
    }
    let Some(Expr {
        kind: ExprKind::Binary(op, left, right),
        ..
    }) = &query.filter
    else {
        return Ok(None);
    };
    if op != "=" {
        return Ok(None);
    }
    let foreign = |expr: &Expr| matches!(&expr.kind, ExprKind::Column(Some(name), _) if !query.sources.iter().any(|source| local(source, name)));
    let (outer, inner) = if foreign(left) {
        (left, right)
    } else if foreign(right) {
        (right, left)
    } else {
        return Ok(None);
    };
    if !matches!(inner.kind, ExprKind::Column(..))
        || query.sources.is_empty()
        || query.distinct
        || query.having.is_some()
        || !query.group_by.is_empty()
        || !query.order.is_empty()
        || query.limit.is_some()
        || query.offset.is_some()
        || !query.unions.is_empty()
        || !query.memberships.is_empty()
    {
        return Err(SqlError::new(
            "0A000",
            "expected a single equality correlation for JSON_AGG",
        ));
    }
    let outer = outer.as_ref().clone();
    query.group_by.push(inner.as_ref().clone());
    query.items.push(Item::Expr(inner.as_ref().clone(), None));
    query.filter = None;
    Ok(Some(outer))
}

pub(in super::super) fn bind(
    needle: Bound,
    output: Type,
    context: BindingContext,
    position: usize,
) -> Result<Bound> {
    let target = output.domain_base().string_cast_type().base_type();
    let input = needle.ty.domain_base().string_cast_type().base_type();
    let integer = |ty| matches!(ty, Type::Int2 | Type::Int4 | Type::Int8);
    // Materialized sets and correlation keys retain their output Value variant.
    // Cast the probe to that variant so catalog identities compare by OID.
    let reference = |ty| {
        matches!(
            ty,
            Type::Regclass
                | Type::Regproc
                | Type::Regtype
                | Type::Regnamespace
                | Type::Registered(_)
        )
    };
    // An untyped subquery probe resolves via the OID equality operator.
    if input == Type::Unknown && reference(target) {
        let oid = bind::coerce_with_context(needle, Type::Oid, context)?;
        return bind::coerce_with_context(oid, target, context);
    }
    if (target == Type::Oid && reference(input))
        || ((target == Type::Oid || reference(target)) && (input == target || input == Type::Oid))
    {
        return bind::coerce_with_context(needle, target, context);
    }
    if !matches!(
        target,
        Type::Int2
            | Type::Int4
            | Type::Int8
            | Type::Bool
            | Type::Text
            | Type::Name
            | Type::Oid
            | Type::Date
            | Type::Uuid
            | Type::Numeric
            | Type::Timestamp(_)
            | Type::Timestamptz(_)
            | Type::Bytea
    ) {
        return Err(SqlError::new("0A000", "unsupported subquery membership type").at(position));
    }
    if input == Type::Unknown {
        return bind::coerce_with_context(needle, target, context);
    }
    // Signed integer widths use the same Value and compare without narrowing.
    if input == target || (integer(input) && integer(target)) {
        return Ok(needle);
    }
    Err(SqlError::new(
        "42883",
        format!(
            "operator does not exist: {} = {}",
            needle.ty.display_name(),
            output.display_name()
        ),
    )
    .at(position))
}

// Bound plans can execute repeatedly with different parameter values. Only the
// current execution owns these sets. Short-circuited predicates never scan them.
type ExistenceKeys = BTreeSet<Vec<Value>>;
type OrderedPairs = Vec<(Value, Value)>;
type CorrelatedGroups = BTreeMap<Value, Vec<Value>>;
pub(crate) struct Inputs<'a> {
    probes: Vec<OnceLock<Result<OrderedPairs>>>,
    arrays: Vec<OnceLock<Result<CorrelatedGroups>>>,
    plans: &'a [PreparedSelect<'a>],
    scalars: Vec<OnceLock<Result<Value>>>,
    sets: Vec<OnceLock<Result<BTreeSet<Value>>>>,
    exists: Vec<OnceLock<Result<ExistenceKeys>>>,
    bytes: Option<Arc<AtomicUsize>>,
    scalar_pairs: AtomicUsize,
}

impl std::fmt::Debug for Inputs<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inputs")
            .field("count", &self.plans.len())
            .finish()
    }
}

impl<'a> Inputs<'a> {
    pub(super) fn new(plans: &'a [PreparedSelect<'a>], parent: Option<&Inputs<'_>>) -> Self {
        let mut bytes = parent.and_then(|p| p.bytes.clone());
        if !plans.is_empty() && bytes.is_none() {
            bytes = Some(Arc::new(AtomicUsize::new(0)));
        }
        Self {
            plans,
            probes: (0..plans.len()).map(|_| OnceLock::new()).collect(),
            arrays: (0..plans.len()).map(|_| OnceLock::new()).collect(),
            scalars: (0..plans.len()).map(|_| OnceLock::new()).collect(),
            exists: (0..plans.len()).map(|_| OnceLock::new()).collect(),
            sets: (0..plans.len()).map(|_| OnceLock::new()).collect(),
            bytes,
            scalar_pairs: AtomicUsize::new(0),
        }
    }

    // A direct lookup with at most one matching row can be left for the
    // final recheck while later equijoin keys are probed. Do not bypass a
    // possible cardinality error or functions with observable side effects.
    pub(super) fn simple_lookup(&self, slot: usize) -> bool {
        let Some(plan) = self.plans.get(slot) else {
            return false;
        };
        let [
            SourcePlan {
                kind: SourceKind::Table(table, _),
                ..
            },
        ] = plan.plans.as_slice()
        else {
            return false;
        };
        let Some(Bound {
            kind: Kind::Binary(op, a, b),
            ..
        }) = &plan.filter
        else {
            return false;
        };
        let (Kind::Column(i), Kind::Literal(value @ Value::Text(_))) = (&a.kind, &b.kind) else {
            return false;
        };
        op == "="
            && matches!(a.ty, Type::Name | Type::Text)
            && a.ty == b.ty
            && plan.outer_parameters.is_empty()
            && plan.aggregates.is_empty()
            && plan.group_by.is_empty()
            && plan.having.is_none()
            && plan.window.is_none()
            && plan.order.is_empty()
            && plan.offset.is_none()
            && plan.count.is_none()
            && plan.union.is_none()
            && plan.memberships.is_empty()
            && matches!(
                plan.projections.as_slice(),
                [Bound {
                    kind: Kind::Column(_),
                    ty: Type::Oid,
                    ..
                }]
            )
            && table
                .rows
                .iter()
                .filter(|row| &row[*i] == value)
                .take(2)
                .count()
                <= 1
    }

    fn groups(
        &self,
        slot: usize,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<&CorrelatedGroups> {
        let cell = self
            .arrays
            .get(slot)
            .ok_or_else(|| SqlError::new("XX000", "invalid correlated subquery slot"))?;
        let groups = cell
            .get_or_init(|| {
                let mut groups = CorrelatedGroups::new();
                let mut count = 0;
                self.plans[slot].visit_rows(parameters, context, &mut |row| {
                    count += 1;
                    if count > MAX_ROWS {
                        return Err(limit("correlated subquery row limit exceeded"));
                    }
                    let [value, group] = row else {
                        return Err(SqlError::new("XX000", "invalid correlated subquery row"));
                    };
                    if group != &Value::Null {
                        let bytes =
                            group.bytes() + value.bytes() + std::mem::size_of::<(Value, Value)>();
                        if self
                            .bytes
                            .as_ref()
                            .unwrap()
                            .fetch_add(bytes, Ordering::Relaxed)
                            + bytes
                            > MAX_BYTES
                        {
                            return Err(limit("correlated subquery memory limit exceeded"));
                        }
                        groups.entry(group.clone()).or_default().push(value.clone());
                    }
                    Ok(true)
                })?;
                Ok(groups)
            })
            .as_ref()
            .map_err(Clone::clone)?;
        Ok(groups)
    }

    pub(in super::super) fn grouped(
        &self,
        slot: usize,
        key: Value,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        let groups = self.groups(slot, parameters, context)?;
        match groups.get(&key).map(Vec::as_slice) {
            None => Ok(Value::Null),
            Some([value]) => Ok(value.clone()),
            _ => Err(SqlError::new(
                "21000",
                "more than one row returned by a subquery used as an expression",
            )),
        }
    }

    pub(in super::super) fn array(
        &self,
        slot: usize,
        key: Value,
        element: Element,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        let groups = self.groups(slot, parameters, context)?;
        let values = groups.get(&key).cloned().unwrap_or_default();
        Self::make_array(values, element)
    }

    pub(in super::super) fn probe(
        &self,
        slot: usize,
        probe: Value,
        element: Element,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        let Value::Array(array) = probe else {
            return Self::make_array(vec![], element);
        };
        let keys: BTreeSet<_> = array.values.iter().filter(|v| **v != Value::Null).collect();
        if keys.is_empty() {
            return Self::make_array(vec![], element);
        }
        let cell = self
            .probes
            .get(slot)
            .ok_or_else(|| SqlError::new("XX000", "invalid ARRAY slot"))?;
        let pairs = cell
            .get_or_init(|| {
                let mut pairs = Vec::new();
                self.plans[slot].visit_rows(parameters, context, &mut |row| {
                    let [value, key] = row else {
                        return Err(SqlError::new("XX000", "invalid ARRAY row"));
                    };
                    let bytes = key.bytes() + value.bytes() + std::mem::size_of::<(Value, Value)>();
                    if pairs.len() >= MAX_ROWS
                        || self
                            .bytes
                            .as_ref()
                            .unwrap()
                            .fetch_add(bytes, Ordering::Relaxed)
                            + bytes
                            > MAX_BYTES
                    {
                        return Err(limit("ARRAY probe input limit exceeded"));
                    }
                    pairs.push((key.clone(), value.clone()));
                    Ok(true)
                })?;
                Ok(pairs)
            })
            .as_ref()
            .map_err(Clone::clone)?;
        if self
            .scalar_pairs
            .fetch_add(pairs.len(), Ordering::Relaxed)
            .saturating_add(pairs.len())
            > 1_000_000
        {
            return Err(limit("correlated ARRAY comparison limit exceeded"));
        }
        let mut values = Vec::new();
        for (key, value) in pairs {
            context.check_timeout()?;
            if keys.contains(key) {
                values.push(value.clone());
            }
        }
        Self::make_array(values, element)
    }

    fn make_array(values: Vec<Value>, element: Element) -> Result<Value> {
        let dimensions = if values.is_empty() {
            vec![]
        } else {
            vec![Dimension {
                lower: 1,
                length: values.len(),
            }]
        };
        let result = Array {
            element,
            dimensions,
            values,
        };
        if !array::valid(&result, element) {
            return Err(limit("ARRAY subquery output exceeds native limits"));
        }
        Ok(Value::Array(Box::new(result)))
    }

    pub(in super::super) fn correlated(
        &self,
        slot: usize,
        filter: &Bound,
        probes: &[Value],
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        let plan = self
            .plans
            .get(slot)
            .ok_or_else(|| SqlError::new("XX000", "invalid scalar subquery slot"))?;
        correlated::execute(
            plan,
            filter,
            probes,
            parameters,
            context,
            &self.scalar_pairs,
        )
    }

    pub(in super::super) fn scalar(
        &self,
        slot: usize,
        outer: &[Value],
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        let cell = self
            .scalars
            .get(slot)
            .ok_or_else(|| SqlError::new("XX000", "invalid scalar subquery slot"))?;
        let run = |parameters: &[Value]| {
            let mut value = None;
            self.plans[slot].visit_rows(parameters, context, &mut |row| {
                if value.is_some() {
                    return Err(SqlError::new(
                        "21000",
                        "more than one row returned by a subquery used as an expression",
                    ));
                }
                if self
                    .bytes
                    .as_ref()
                    .unwrap()
                    .fetch_add(row[0].bytes(), Ordering::Relaxed)
                    + row[0].bytes()
                    > MAX_BYTES
                {
                    return Err(limit("scalar subquery memory limit exceeded"));
                }
                value = Some(row[0].clone());
                Ok(true)
            })?;
            Ok(value.unwrap_or(Value::Null))
        };
        let probes = &self.plans[slot].outer_parameters;
        if probes.is_empty() {
            return cell.get_or_init(|| run(parameters)).clone();
        }
        if self.scalar_pairs.fetch_add(1, Ordering::Relaxed) >= 10000 {
            return Err(limit("dependent series call limit exceeded"));
        }
        let mut args = parameters.to_vec();
        for &(i, _) in probes {
            args.push(
                outer
                    .get(i)
                    .ok_or_else(|| SqlError::new("XX000", "invalid series correlation"))?
                    .clone(),
            );
        }
        run(&args)
    }

    pub(in super::super) fn exists(
        &self,
        slot: usize,
        key: &[Value],
        outer: &[Value],
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        if key.contains(&Value::Null) {
            return Ok(Value::Bool(false));
        }
        let cell = self
            .exists
            .get(slot)
            .ok_or_else(|| SqlError::new("XX000", "invalid EXISTS slot"))?;
        let plan = &self.plans[slot];
        if !plan.outer_parameters.is_empty() {
            if self.scalar_pairs.fetch_add(1, Ordering::Relaxed) >= 10000 {
                return Err(limit("dependent EXISTS call limit exceeded"));
            }
            let mut args = parameters.to_vec();
            for &(i, _) in &plan.outer_parameters {
                args.push(
                    outer
                        .get(i)
                        .ok_or_else(|| SqlError::new("XX000", "invalid EXISTS correlation"))?
                        .clone(),
                );
            }
            let mut found = false;
            plan.visit_rows(&args, context, &mut |_| {
                found = true;
                Ok(false)
            })?;
            return Ok(Value::Bool(found));
        }
        let values = cell
            .get_or_init(|| {
                let mut values = BTreeSet::new();
                let mut count = 0;
                self.plans[slot].visit_rows(parameters, context, &mut |row| {
                    count += 1;
                    if count > MAX_ROWS {
                        return Err(limit("EXISTS input row limit exceeded"));
                    }
                    if !row.contains(&Value::Null) && !values.contains(row) {
                        let size = 64
                            + row
                                .iter()
                                .map(|v| v.bytes() + std::mem::size_of::<Value>())
                                .sum::<usize>();
                        if self
                            .bytes
                            .as_ref()
                            .unwrap()
                            .fetch_add(size, Ordering::Relaxed)
                            + size
                            > MAX_BYTES
                        {
                            return Err(limit("EXISTS memory limit exceeded"));
                        }
                        values.insert(row.to_vec());
                    }
                    Ok(!key.is_empty())
                })?;
                Ok(values)
            })
            .as_ref()
            .map_err(Clone::clone)?;
        Ok(Value::Bool(values.contains(key)))
    }

    fn row_test(
        &self,
        slot: usize,
        fields: Vec<(Type, Value)>,
        negate: bool,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        let key = fields.into_iter().map(|(_, v)| v).collect::<Vec<_>>();
        // A slot belongs to one predicate. Materialize tuple keys in the
        // same bounded store as EXISTS, retaining nulls for unknown results.
        let values = self
            .exists
            .get(slot)
            .ok_or_else(|| SqlError::new("XX000", "invalid row membership slot"))?
            .get_or_init(|| {
                let mut rows = BTreeSet::new();
                let mut count = 0;
                self.plans[slot].visit_rows(parameters, context, &mut |row| {
                    count += 1;
                    if count > MAX_ROWS {
                        return Err(limit("membership input row limit exceeded"));
                    }
                    if row.len() != key.len() {
                        return Err(SqlError::new("XX000", "invalid membership row"));
                    }
                    if !rows.contains(row) {
                        let bytes = 64
                            + row
                                .iter()
                                .map(|v| v.bytes() + std::mem::size_of::<Value>())
                                .sum::<usize>();
                        if self
                            .bytes
                            .as_ref()
                            .unwrap()
                            .fetch_add(bytes, Ordering::Relaxed)
                            + bytes
                            > MAX_BYTES
                        {
                            return Err(limit("membership memory limit exceeded"));
                        }
                        rows.insert(row.to_vec());
                    }
                    Ok(true)
                })?;
                Ok(rows)
            })
            .as_ref()
            .map_err(Clone::clone)?;
        if !key.contains(&Value::Null) && values.contains(&key) {
            return Ok(Value::Bool(!negate));
        }
        // With no exact match, a row containing no definitely unequal
        // pair makes the result unknown for both IN and NOT IN.
        for row in values {
            context.check_timeout()?;
            if self.scalar_pairs.fetch_add(1, Ordering::Relaxed) >= MAX_TABLE_ROWS {
                return Err(limit("row membership comparison limit exceeded"));
            }
            if row
                .iter()
                .zip(&key)
                .all(|(a, b)| *a == Value::Null || *b == Value::Null || a == b)
            {
                return Ok(Value::Null);
            }
        }
        Ok(Value::Bool(negate))
    }

    pub(in super::super) fn test(
        &self,
        slot: usize,
        value: Value,
        negate: bool,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        if let Value::Record(record) = value {
            return self.row_test(slot, record.into_fields(), negate, parameters, context);
        }
        let cell = self
            .sets
            .get(slot)
            .ok_or_else(|| SqlError::new("XX000", "invalid subquery slot"))?;
        let set = cell
            .get_or_init(|| {
                let mut values = BTreeSet::new();
                let mut count = 0;
                self.plans[slot].visit_rows(parameters, context, &mut |row| {
                    count += 1;
                    if count > MAX_ROWS {
                        return Err(limit("membership input row limit exceeded"));
                    }
                    let [key] = row else {
                        return Err(SqlError::new("XX000", "invalid membership row"));
                    };
                    if !values.contains(key) {
                        let size = key.bytes() + std::mem::size_of::<Value>();
                        if self
                            .bytes
                            .as_ref()
                            .unwrap()
                            .fetch_add(size, Ordering::Relaxed)
                            + size
                            > MAX_BYTES
                        {
                            return Err(limit("membership memory limit exceeded"));
                        }
                        values.insert(key.clone());
                    }
                    Ok(true)
                })?;
                Ok(values)
            })
            .as_ref()
            .map_err(Clone::clone)?;
        if set.is_empty() {
            return Ok(Value::Bool(negate));
        }
        if value == Value::Null {
            return Ok(Value::Null);
        }
        if set.contains(&value) {
            return Ok(Value::Bool(!negate));
        }
        if set.contains(&Value::Null) {
            return Ok(Value::Null);
        }
        Ok(Value::Bool(negate))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{parser, run};

    #[test]
    fn membership_snapshot_keeps_nested_sources_across_drop() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE choices (n int)", &mut catalog).unwrap();
        run("INSERT INTO choices VALUES (7)", &mut catalog).unwrap();
        let sql = "SELECT 7 IN (SELECT 7 WHERE 7 IN (SELECT n FROM choices UNION SELECT 3))";
        let Statement::Select(query) = parser::parse(sql).unwrap() else {
            unreachable!()
        };
        let snapshot = catalog.snapshot_for_select(&query, MAX_BYTES).unwrap();
        assert!(
            catalog
                .snapshot_for_select(&query, snapshot.payload_bytes() - 1)
                .is_err()
        );
        run("DROP TABLE choices", &mut catalog).unwrap();
        let result = prepare_select(query, snapshot.catalog())
            .unwrap()
            .execute()
            .unwrap();
        assert_eq!(result.rows, vec![vec![Value::Bool(true)]]);
        assert_eq!(run(sql, &mut catalog).err().unwrap().code, "42P01");
    }

    #[test]
    fn nested_sets_respect_scope_and_execution_limits() {
        let mut catalog = Catalog::default();
        let mut sql = String::from("SELECT 7");
        for _ in 0..6 {
            sql = format!("SELECT 7 WHERE 7 IN ({sql})");
        }
        assert_eq!(
            run(&sql, &mut catalog).unwrap().rows,
            vec![vec![Value::Integer(7)]]
        );
        run("CREATE TABLE items (n int)", &mut catalog).unwrap();
        let values = vec!["(1)"; 100].join(",");
        run(&format!("INSERT INTO items VALUES {values}"), &mut catalog).unwrap();
        let over = "1 IN (SELECT a.n FROM items a, items b UNION ALL SELECT 1)";
        assert_eq!(
            run(&format!("SELECT {over}"), &mut catalog)
                .err()
                .unwrap()
                .code,
            "54000"
        );
        let lazy = format!("SELECT CASE WHEN false THEN {over} ELSE true END");
        assert_eq!(
            run(&lazy, &mut catalog).unwrap().rows,
            vec![vec![Value::Bool(true)]]
        );
    }
}
