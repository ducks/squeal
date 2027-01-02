use super::super::discovery::Kind as Scalar;
use super::super::parser::{Conflict, ConflictTarget, ExprKind, InsertColumn, MutationScope};
use super::super::{inference, parameters};
use super::*;
mod effects;
mod path;

#[derive(Clone)]
struct Assignment {
    index: usize,
    ty: Type,
    path: Vec<path::Step>,
}
use crate::sql::{copy_input::CopyProgress, parser::CopyOptions};

#[derive(Clone, Default)]
struct CopyPlan {
    marker: Option<String>,
    marked: Vec<(usize, usize)>,
    ignore: bool,
    filter: Option<Bound>,
    progress: CopyProgress,
}

#[derive(Default)]
struct InsertState {
    progress: Option<(CopyProgress, usize)>,
    affected: Vec<(u32, usize)>,
    updated: Vec<(String, usize)>,
}

impl InsertState {
    fn replaced(&mut self, oid: u32, name: &str, old: usize, last: usize) {
        // Removing the old tuple shifts every following live slot in this
        // leaf. Preserve command order in the transition table and identify
        // prior writes at their new slots for the cardinality check.
        for (id, slot) in &mut self.affected {
            if *id == oid && *slot > old {
                *slot -= 1
            }
        }
        for (leaf, slot) in &mut self.updated {
            if leaf == name && *slot > old {
                *slot -= 1
            }
        }
        self.affected.push((oid, last));
        self.updated.push((name.to_owned(), last));
    }
}

#[derive(Clone, PartialEq)]
enum Returned {
    Integer(i32),
    Whole(String),
    Ctid,
    Column(usize),
    TableOid(Type),
}

fn returned_oid(ty: Type, oid: u32) -> Value {
    if ty == Type::Regclass {
        Value::Relation(oid)
    } else {
        Value::Integer(oid.into())
    }
}
#[derive(Clone)]
pub(crate) struct PreparedInsert {
    queries: Option<Box<mutation::WriteQueries>>,
    conflict: Option<Box<Conflict>>,
    copy_from: Option<Box<CopyPlan>>,
    returning: Vec<Returned>,
    conflict_order: Vec<usize>,
    view_name: Option<String>,
    target_oid: Option<u32>,
    not_null: BTreeSet<usize>,
    not_null_names: Option<BTreeMap<usize, String>>,
    target: RelationName,
    schema: Vec<(String, Type)>,
    checks: BTreeMap<String, String>,
    check_plan: Vec<(String, Bound)>,
    defaults: BTreeMap<usize, defaults::StoredDefault>,
    indexes: Vec<usize>,
    written: usize,
    assignments: Vec<Assignment>,
    evaluation_order: Vec<usize>,
    rows: Vec<Vec<Bound>>,
    projected: Vec<Vec<Value>>,
    projected_defaults: Vec<Bound>,
    parameter_types: Vec<Type>,
    regclass_targets: Vec<u32>,
}

#[cfg(test)]
pub(in super::super) fn prepare_insert(
    name: RelationName,
    columns: Option<Vec<InsertColumn>>,
    inputs: Vec<Vec<Expr>>,
    catalog: &Catalog,
    parameter_types: &[Type],
) -> Result<PreparedInsert> {
    prepare_insert_with_context(
        name,
        columns,
        inputs,
        catalog,
        parameter_types,
        BindingContext::default(),
    )
}

// A column alias list on generate_series produces a derived identity
// projection. Only descend through a pure one-column passthrough.
fn projected_series<'a>(plan: &'a PreparedSelect<'_>) -> Option<&'a [Bound]> {
    if plan.union.is_some()
        || !plan.memberships.is_empty()
        || plan.distinct
        || plan.distinct_on.is_some()
        || plan.window.is_some()
        || plan.xip.is_some()
        || plan.filter.is_some()
        || !plan.order.is_empty()
        || !plan.group_by.is_empty()
        || plan.having.is_some()
        || !plan.aggregates.is_empty()
        || plan.offset.is_some()
        || plan.count.is_some()
    {
        return None;
    }
    let [source] = plan.plans.as_slice() else {
        return None;
    };
    match &source.kind {
        SourceKind::Series(args) => Some(args),
        SourceKind::Derived(inner, _)
            if matches!(
                inner.projections.as_slice(),
                [Bound {
                    kind: Kind::Column(0),
                    ..
                }]
            ) =>
        {
            projected_series(inner)
        }
        _ => None,
    }
}

pub(in super::super) fn prepare_insert_select(
    name: RelationName,
    columns: Option<Vec<InsertColumn>>,
    select: Select,
    catalog: &Catalog,
    context: EvaluationContext,
    conflict: Option<Box<Conflict>>,
    working_columns: &[Column],
) -> Result<PreparedInsert> {
    use super::super::parser::{ExprKind, Item};
    let unknown = select
        .items
        .iter()
        .map(|item| {
            matches!(
                item,
                Item::Expr(
                    Expr {
                        kind: ExprKind::Literal(_, Type::Unknown),
                        ..
                    },
                    _
                )
            )
        })
        .collect::<Vec<_>>();
    let preserve_literals =
        select.unions.is_empty() && select.items.iter().all(|i| matches!(i, Item::Expr(..)));
    let plan = prepare_select_with_parameters_with_context(
        select,
        catalog,
        &[],
        BindingContext {
            working_columns,
            ..context.into()
        },
    )?;
    let literal = |(index, field): (usize, &Bound), value| Expr {
        kind: ExprKind::Literal(
            value,
            if preserve_literals && unknown[index] {
                Type::Unknown
            } else {
                field.ty
            },
        ),
        position: 1,
    };
    // Validate target types even if no source rows qualify.
    let template = plan
        .projections
        .iter()
        .enumerate()
        .map(|f| literal(f, Value::Null))
        .collect();
    let mut empty = prepare_insert_with_context(
        name.clone(),
        columns.clone(),
        vec![template],
        catalog,
        &[],
        context.into(),
    )?;
    if plan.union.is_some()
        && conflict.is_none()
        && empty.indexes.iter().copied().eq(0..empty.schema.len())
        && empty.schema.len() == plan.projections.len()
        && empty
            .schema
            .iter()
            .zip(&plan.projections)
            .all(|((_, ty), expr)| {
                matches!(
                    ty,
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Bool | Type::Text
                ) && *ty == expr.ty
            })
    {
        let mut bytes = 0;
        empty.rows.clear();
        plan.visit_rows(&[], context.with_relations(&plan.relations), &mut |row| {
            if empty.projected.len() == MAX_TABLE_ROWS {
                return Err(limit("INSERT source row limit exceeded"));
            }
            bytes = budget(bytes, std::mem::size_of::<Vec<Value>>())?;
            for value in row {
                bytes = budget(bytes, value.bytes().max(std::mem::size_of::<Value>()))?;
            }
            empty.projected.push(row.to_vec());
            Ok(true)
        })?;
        return Ok(empty);
    }
    // For a representation-compatible series projection retain the
    // produced values. Binding a new expression tree per cell would exceed
    // the statement budget even when all the rows fit easily in the table.
    if let Some(args) = projected_series(&plan) {
        if conflict.is_none()
            && empty.indexes.len() == plan.projections.len()
            && empty.assignments.iter().all(|a| a.path.is_empty())
            && empty
                .indexes
                .iter()
                .zip(&plan.projections)
                .all(|(&column, expr)| {
                    let ty = &empty.schema[column].1;
                    matches!(
                        ty,
                        Type::Uuid
                            | Type::Int2
                            | Type::Int4
                            | Type::Int8
                            | Type::Bool
                            | Type::Text
                            | Type::Scalar(
                                crate::sql::discovery::Kind::Point
                                    | crate::sql::discovery::Kind::Box
                                    | crate::sql::discovery::Kind::Circle
                            )
                            | Type::Array(
                                crate::sql::array::Element::Int4
                                    | crate::sql::array::Element::Int8
                                    | crate::sql::array::Element::Text
                            )
                    ) && (*ty == expr.ty
                        || matches!(
                            (expr.ty, *ty),
                            (Type::Unknown, Type::Text)
                                | (Type::Int2, Type::Int4 | Type::Int8)
                                | (Type::Int4, Type::Int8)
                        ))
                })
        {
            let context = context.with_relations(&plan.relations);
            let mut bytes = 0;
            // Keep one bound default per omitted column. Effects such as
            // nextval belong to execution, once for each produced row.
            let template = empty.rows.pop().expect("prepared template");
            empty.projected_defaults = template.into_iter().skip(empty.written).collect();
            series::visit(args, &[], &[], context, MAX_TABLE_ROWS, |value| {
                let row = [value];
                let mut projected = vec![Value::Null; empty.schema.len()];
                let context = context.with_row_number(empty.projected.len() as u64);
                bytes = budget(bytes, std::mem::size_of::<Vec<Value>>())?;
                bytes = budget(bytes, empty.schema.len() * std::mem::size_of::<Value>())?;
                for (&column, expr) in empty.indexes.iter().zip(&plan.projections) {
                    let value = bind::evaluate(expr, &row, &[], context)?;
                    bytes = budget(
                        bytes,
                        value.bytes().saturating_sub(std::mem::size_of::<Value>()),
                    )?;
                    projected[column] = value;
                }
                empty.projected.push(projected);
                Ok(())
            })?;
            return Ok(empty);
        }
    }
    let mut inputs = Vec::new();
    let mut bytes = 0;
    plan.visit_rows(&[], context.with_relations(&plan.relations), &mut |row| {
        if inputs.len() == MAX_ROWS {
            return Err(limit("INSERT source row limit exceeded"));
        }
        let mut input = Vec::with_capacity(row.len());
        for (field, value) in plan.projections.iter().enumerate().zip(row) {
            bytes = budget(bytes, std::mem::size_of::<Expr>() + value.bytes())?;
            input.push(literal(field, value.clone()));
        }
        inputs.push(input);
        Ok(true)
    })?;
    if inputs.is_empty() {
        empty.rows.clear();
        return Ok(empty.with_conflict(conflict));
    }
    Ok(
        prepare_insert_with_context(name, columns, inputs, catalog, &[], context.into())?
            .with_conflict(conflict),
    )
}

pub(in super::super) fn prepare_insert_with_context(
    name: RelationName,
    columns: Option<Vec<InsertColumn>>,
    mut inputs: Vec<Vec<Expr>>,
    catalog: &Catalog,
    parameter_types: &[Type],
    binding: BindingContext,
) -> Result<PreparedInsert> {
    let targets = super::super::regclass::resolve_rows(
        &mut inputs,
        &catalog.relation_names(),
        binding.search_path,
    )?;
    parameters::resolve_rows(&mut inputs, parameter_types)?;
    prepare_bound(
        name,
        columns,
        inputs,
        catalog,
        parameter_types,
        None,
        binding,
    )
    .map(|mut plan| {
        plan.regclass_targets.extend(targets);
        plan
    })
}

#[cfg(test)]
pub(in super::super) fn prepare_insert_with_inferred_parameters(
    name: RelationName,
    columns: Option<Vec<InsertColumn>>,
    inputs: Vec<Vec<Expr>>,
    catalog: &Catalog,
    initial_types: &[Type],
) -> Result<PreparedInsert> {
    prepare_insert_values(
        name,
        columns,
        inputs,
        Vec::new(),
        catalog,
        Some(initial_types),
        BindingContext::default(),
    )
}

pub(in super::super) fn prepare_insert_values(
    name: RelationName,
    columns: Option<Vec<InsertColumn>>,
    mut inputs: Vec<Vec<Expr>>,
    queries: Vec<Select>,
    catalog: &Catalog,
    initial: Option<&[Type]>,
    binding: BindingContext,
) -> Result<PreparedInsert> {
    if queries.is_empty() && initial.is_none() {
        if let Some(definition) = catalog.views.get(&name.name) {
            require_writable_with_path(&name, binding.search_path, "relation")?;
            let view = view_query::StoredQuery::decode(definition.as_bytes())?;
            if let Some(target) = view.insert_target(catalog)? {
                let mut plan =
                    prepare_insert_with_context(target, columns, inputs, catalog, &[], binding)?;
                plan.view_name = Some(name.name);
                return Ok(plan);
            }
        }
        return prepare_insert_with_context(name, columns, inputs, catalog, &[], binding);
    }
    let mut targets = super::super::regclass::resolve_rows(
        &mut inputs,
        &catalog.relation_names(),
        binding.search_path,
    )?;
    let inference = if let Some(types) = initial {
        Some(inference::attach_rows(&mut inputs, types)?)
    } else {
        parameters::resolve_rows(&mut inputs, &[])?;
        None
    };
    let nested = mutation::WriteQueries::bind(
        queries,
        catalog,
        initial,
        inference.as_ref(),
        binding,
        &mut targets,
        false,
    )?;
    let mut plan = prepare_bound(
        name,
        columns,
        inputs,
        catalog,
        initial.unwrap_or_default(),
        inference,
        BindingContext {
            membership_types: &nested.types,
            ..binding
        },
    )?;
    plan.regclass_targets.extend(targets);
    if !nested.types.is_empty() {
        plan.queries = Some(Box::new(nested));
    }
    Ok(plan)
}

// Operator errors use the operator's location. A row-width error instead
// points at the first token of the transformed source expression.
fn expression_start(mut expr: &Expr) -> usize {
    let mut start = usize::MAX;
    while let ExprKind::Binary(_, left, _)
    | ExprKind::Cast(left, ..)
    | ExprKind::Field(left, _)
    | ExprKind::Is(left, ..)
    | ExprKind::In(left, ..)
    | ExprKind::ScalarArray(_, left, ..) = &expr.kind
    {
        if let ExprKind::Cast(_, _, Some(position), _) = &expr.kind {
            start = start.min(*position);
        }
        expr = left;
    }
    start.min(expr.position)
}

fn prepare_bound(
    mut name: RelationName,
    mut columns: Option<Vec<InsertColumn>>,
    inputs: Vec<Vec<Expr>>,
    catalog: &Catalog,
    initial_types: &[Type],
    inference: Option<std::sync::Arc<inference::Context>>,
    binding: BindingContext,
) -> Result<PreparedInsert> {
    let mut binding = binding.with_enums(catalog.enum_types());
    binding.routines = Some(catalog.routine_registry());
    require_writable_with_path(&name, binding.search_path, "relation")?;
    catalog.require_ordinary(&name.name)?;
    if let Some(definition) = catalog.views.get(&name.name) {
        let view = view_query::StoredQuery::decode(definition.as_bytes())?;
        if matches!(
            view.resolved_query(catalog)?.sources.as_slice(),
            [Source::Sample(..)]
        ) {
            return Err(SqlError::new("55000",format!(r#"cannot insert into view "{}""#,name.name))
                .detail("Views containing TABLESAMPLE are not automatically updatable.")
                .hint("To enable inserting into the view, provide an INSTEAD OF INSERT trigger or an unconditional ON INSERT DO INSTEAD rule."));
        }
    }
    let table = table_with_path(catalog, &name, binding.search_path)?;
    // A prepared write targets the resolved relation, even after a path change.
    if name.schema.is_none() {
        name.schema = Some("public".into());
    }
    if inputs.len() > MAX_ROWS {
        return Err(limit("table row limit exceeded"));
    }
    let mut indexes = Vec::new();
    let mut regclass_targets = Vec::new();
    let mut assignments: Vec<Assignment> = Vec::new();
    if let Some(targets) = &mut columns {
        for target in targets {
            let column = &target.name;
            let index = table
                .columns
                .iter()
                .position(|c| c.name == *column)
                .ok_or_else(|| {
                    SqlError::new("42703", format!("column \"{column}\" does not exist"))
                })?;
            if assignments
                .iter()
                .any(|a| a.index == index && (a.path.is_empty() || target.path.is_empty()))
            {
                let mut error = SqlError::new(
                    "42701",
                    format!("column \"{column}\" specified more than once"),
                );
                error.position = target.position;
                return Err(error);
            }
            let (ty, path) = path::bind_path(
                target,
                table.columns[index].ty,
                catalog,
                binding,
                initial_types,
                inference.as_ref(),
                &mut regclass_targets,
            )?;
            assignments.push(Assignment { index, ty, path });
            indexes.push(index);
        }
    } else {
        indexes.extend(0..table.columns.len());
    }
    let mut rows = Vec::with_capacity(inputs.len());
    let check_plan = checks::active(table, catalog)?;
    let mut default_bytes = checks::plan_bytes(&check_plan)
        + table.metadata_bytes()
        + table
            .defaults
            .values()
            .map(defaults::StoredDefault::bytes)
            .sum::<usize>();
    let width = inputs.first().map_or(0, Vec::len);
    // A multirow VALUES RTE evaluates its supplied expressions before the
    // INSERT projection fills omitted columns. Single-row VALUES is projected
    // directly in attribute order (PostgreSQL analyze.c:transformInsertStmt).
    // Keep a slot per supplied expression, even for repeated partial
    // assignments to a single destination. Append omitted defaults last.
    for (index, column) in table.columns.iter().enumerate() {
        if !assignments.iter().any(|a| a.index == index) {
            assignments.push(Assignment {
                index,
                ty: column.ty,
                path: Vec::new(),
            });
        }
    }
    let mut evaluation_order: Vec<_> = (0..assignments.len()).collect();
    if inputs.len() <= 1 {
        evaluation_order.sort_by_key(|slot| assignments[*slot].index);
    }
    for input in inputs {
        if input.len() != width {
            let mut error = SqlError::new("42601", "VALUES lists must all be the same length");
            error.position = input.first().map(expression_start);
            return Err(error);
        }
        if let Some(extra) = input.get(indexes.len()) {
            return Err(
                SqlError::new("42601", "INSERT has more expressions than target columns")
                    .at(expression_start(extra)),
            );
        }
        if let Some(missing) = columns
            .as_ref()
            .and_then(|targets| targets.get(input.len()))
        {
            let mut error =
                SqlError::new("42601", "INSERT has more target columns than expressions");
            error.position = missing.position;
            if matches!(input.as_slice(), [Expr { kind: ExprKind::Row(fields), .. }] if fields.len() == indexes.len())
            {
                error = error.hint(concat!(
                    "The insertion source is a row expression containing the same number of columns ",
                    "expected by the INSERT. Did you accidentally use extra parentheses?"
                ));
            }
            return Err(error);
        }
        let mut row = Vec::with_capacity(input.len());
        // PostgreSQL transforms a whole VALUES row before assigning its target types.
        let expressions = input
            .iter()
            .zip(&indexes)
            .enumerate()
            .map(|(slot, (expr, index))| {
                if matches!(expr.kind, super::super::parser::ExprKind::Default) {
                    if let Some(step) = assignments[slot].path.first() {
                        let message = match step {
                            path::Step::Index(..) => "cannot set an array element to DEFAULT",
                            path::Step::Field(..) => "cannot set a subfield to DEFAULT",
                        };
                        let mut error = SqlError::new("0A000", message);
                        error.position = columns.as_ref().and_then(|c| c[slot].position);
                        return Err(error);
                    }
                    default_bound(catalog, table, *index, &mut default_bytes)
                } else {
                    table.check_assignment(*index, false)?;
                    bind::bind_with_context(expr, &[], binding)
                }
            })
            .collect::<Result<Vec<_>>>()?;
        for ((bound, index), expr) in expressions.into_iter().zip(&indexes).zip(&input) {
            let target = assignments[row.len()].ty;
            if bound.ty == Type::Record
                && !matches!(bound.kind, Kind::Row(_))
                && matches!(target.domain_base(), Type::Composite(_))
            {
                let name = match target {
                    Type::Domain(d) => catalog
                        .enum_types()
                        .definitions
                        .get(&(d.oid() as u32))
                        .map(|def| crate::sql::regclass::quote(&def.name)),
                    _ => None,
                }
                .unwrap_or_else(|| crate::sql::base::name(target, catalog.enum_types()));
                return Err(
                    SqlError::new("42846", format!("cannot cast type record to {name}"))
                        .at(expr.position),
                );
            }
            let mut column = table.columns[*index].clone();
            column.ty = target;
            validate_assignment(&bound, &column, expr.position)?;
            let unknown = bound.ty == Type::Unknown;
            row.push(
                bind::coerce_with_context(bound, target, binding).map_err(|error| {
                    // Input syntax errors point at the literal. Overflow from
                    // applying a numeric typmod occurs after input conversion.
                    if unknown && target.is_numeric() && error.code == "22P02" {
                        return error.at(expr.position);
                    }
                    if unknown
                        && matches!(
                            target,
                            Type::Oid
                                | Type::Uuid
                                | Type::TxidSnapshot
                                | Type::Int4MultiRange
                                | Type::MultiRange(_)
                                | Type::PgLsn
                                | Type::Regtype
                                | Type::Int2
                                | Type::Int4
                                | Type::Int8
                                | Type::Scalar(
                                    Scalar::Time
                                        | Scalar::Interval
                                        | Scalar::Cidr
                                        | Scalar::Int2Vector
                                        | Scalar::JsonPath
                                        | Scalar::Tid
                                        | Scalar::OidVector
                                        | Scalar::Point
                                        | Scalar::Box
                                        | Scalar::Polygon
                                        | Scalar::Line
                                        | Scalar::Lseg
                                        | Scalar::Circle
                                        | Scalar::Money
                                        | Scalar::Macaddr
                                        | Scalar::Macaddr8
                                )
                                | Type::IntervalModified(_)
                                | Type::TimeModified(_)
                                | Type::Timetz(_)
                                | Type::Timestamp(_)
                                | Type::Timestamptz(_)
                                | Type::Scalar(crate::sql::discovery::Kind::Path)
                                | Type::Float4
                                | Type::Float8
                                | Type::Bytea
                                | Type::Date
                                | Type::Inet
                                | Type::Json
                                | Type::Jsonb
                                | Type::Array(_)
                        )
                    {
                        error.at(expr.position)
                    } else {
                        error
                    }
                })?,
            );
        }
        for assignment in &assignments[row.len()..] {
            row.push(default_bound(
                catalog,
                table,
                assignment.index,
                &mut default_bytes,
            )?);
        }
        rows.push(row);
    }
    let parameter_types = if let Some(context) = inference {
        for step in assignments.iter_mut().flat_map(|a| &mut a.path) {
            if let path::Step::Index(_, expr) = step {
                inference::finish(expr)?;
            }
        }
        for expr in rows.iter_mut().flatten() {
            inference::finish(expr)?;
        }
        context.resolved_types()?
    } else {
        initial_types.to_vec()
    };
    Ok(PreparedInsert {
        queries: None,
        conflict: None,
        copy_from: None,
        returning: Vec::new(),
        conflict_order: Vec::new(),
        view_name: None,
        target_oid: catalog.relation_oids.get(&name.name).copied(),
        not_null: table.not_null.clone(),
        not_null_names: table.not_null_names.clone(),
        regclass_targets,
        target: name,
        checks: table.checks.clone(),
        check_plan,
        defaults: table.defaults.clone(),
        schema: table
            .columns
            .iter()
            .map(|c| (c.name.clone(), c.ty))
            .collect(),
        indexes,
        written: width,
        assignments,
        evaluation_order,
        projected: Vec::new(),
        projected_defaults: Vec::new(),
        rows,
        parameter_types,
    })
}

fn default_bound(
    catalog: &Catalog,
    table: &Table,
    index: usize,
    bytes: &mut usize,
) -> Result<Bound> {
    if let Some(default) = table.defaults.get(&index) {
        *bytes = bytes
            .checked_add(default.bytes())
            .filter(|total| *total <= MAX_BYTES)
            .ok_or_else(|| limit("prepared INSERT default memory limit exceeded"))?;
    }
    table.defaults.get(&index).map_or_else(
        || {
            // An omitted UUID domain value still needs a conversion. Its
            // CHECK function may reject NULL even without a NOT NULL clause.
            let ty = table.columns[index].ty;
            if matches!(ty, Type::Domain(super::super::domains::Domain::UserUuid(_))) {
                return bind::coerce(
                    Bound {
                        kind: Kind::Literal(Value::Null),
                        ty: Type::Uuid,
                        label: "?column?".into(),
                    },
                    ty,
                );
            }
            Ok(Bound {
                kind: if table.columns[index].ty
                    == Type::Domain(super::super::domains::Domain::TimeStamp)
                {
                    Kind::TransactionTimestamp(Some(2))
                } else {
                    let value = catalog.enum_types().default_value(ty)?;
                    if value != Value::Null {
                        *bytes = bytes
                            .checked_add(value.bytes())
                            .filter(|n| *n <= MAX_BYTES)
                            .ok_or_else(|| {
                                limit("prepared INSERT default memory limit exceeded")
                            })?;
                    }
                    Kind::Literal(value)
                },
                ty: table.columns[index].ty,
                label: "?column?".into(),
            })
        },
        |default| default.bound(table.columns[index].ty),
    )
}

pub(in crate::sql) fn validate_assignment(
    bound: &Bound,
    column: &Column,
    position: usize,
) -> Result<()> {
    let target = column.ty.domain_base();
    if bound.ty.domain_base() != target
        && bound.ty != Type::Unknown
        && !matches!((&bound.kind, target), (Kind::Row(_), Type::Composite(_)))
        && !matches!(
            target,
            Type::Text | Type::Character(_) | Type::Varchar(_) | Type::Name
        )
        && !super::super::money::has_cast(bound.ty, target)
        && !matches!(
            (bound.ty, target),
            (Type::Text, Type::Char)
                | (Type::Inet, Type::Scalar(Scalar::Cidr))
                | (Type::Scalar(Scalar::Cidr), Type::Inet)
        )
        && !matches!(
            (bound.ty.numeric_base(), target.numeric_base()),
            (
                Type::Numeric,
                Type::Int2 | Type::Int4 | Type::Int8 | Type::Float4 | Type::Float8 | Type::Numeric
            ) | (Type::Int2 | Type::Int4 | Type::Int8, Type::Numeric)
                | (
                    Type::Float4 | Type::Float8,
                    Type::Int2 | Type::Int4 | Type::Int8
                )
                | (
                    Type::Int2 | Type::Int4 | Type::Int8,
                    Type::Float4 | Type::Float8
                )
                | (Type::Float4, Type::Float8)
                | (Type::Float8, Type::Float4)
                | (
                    Type::Bit(_) | Type::Varbit(_),
                    Type::Bit(_) | Type::Varbit(_)
                )
                | (
                    Type::IntervalModified(_) | Type::Scalar(Scalar::Interval),
                    Type::IntervalModified(_) | Type::Scalar(Scalar::Interval)
                )
                | (
                    Type::TimeModified(_) | Type::Scalar(Scalar::Time),
                    Type::TimeModified(_) | Type::Scalar(Scalar::Time)
                )
                | (Type::Timetz(_), Type::Timetz(_))
                | (Type::Timestamp(_), Type::Timestamp(_))
                | (Type::Halfvec(_), Type::Halfvec(_))
                | (Type::Vector(_), Type::Vector(_))
                | (
                    Type::Timestamptz(_),
                    Type::Timestamptz(_) | Type::Timestamp(_) | Type::Date
                )
                | (Type::Timestamp(_) | Type::Date, Type::Timestamptz(_))
                | (Type::Array(_), Type::Array(_))
                | (Type::Json, Type::Jsonb)
                | (Type::Jsonb, Type::Json)
                | (Type::Date, Type::Timestamp(_))
                | (Type::Timestamp(_), Type::Date)
                | (
                    Type::Int2 | Type::Int4 | Type::Int8,
                    Type::Int2 | Type::Int4 | Type::Int8
                )
                | (Type::Oid, Type::Int4 | Type::Int8)
                | (Type::Int2 | Type::Int4 | Type::Int8, Type::Oid)
                | (
                    Type::Regclass | Type::Regtype,
                    Type::Int4 | Type::Int8 | Type::Oid
                )
                | (
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Oid,
                    Type::Regclass | Type::Regtype
                )
                | (Type::Regproc, Type::Int4 | Type::Int8 | Type::Oid)
                | (
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Oid,
                    Type::Regproc
                )
        )
    {
        return Err(SqlError::new(
            "42804",
            format!(
                "column \"{}\" is of type {} but expression is of type {}",
                column.name,
                target.display_name(),
                bound.ty.display_name()
            ),
        )
        .at(position)
        .hint("You will need to rewrite or cast the expression."));
    }
    Ok(())
}

use crate::sql::parser::ConflictExpression;

enum Arbiter {
    Gist(usize),
    Unique(Vec<UniqueArbiter>),
}
struct UniqueArbiter {
    keys: Vec<(usize, ConflictExpression)>,
    nulls_equal: bool,
    predicate: Option<index_predicate::Predicate>,
}
impl UniqueArbiter {
    fn matches(&self, old: &[Value], row: &[Value]) -> bool {
        self.keys.iter().all(|&(i, expression)| {
            let (a, b) = (&old[i], &row[i]);
            match (expression, a, b) {
                (ConflictExpression::Coalesce(_), Value::Null, Value::Null) => true,
                (ConflictExpression::Coalesce(fallback), Value::Null, Value::Integer(n))
                | (ConflictExpression::Coalesce(fallback), Value::Integer(n), Value::Null) => {
                    i64::from(fallback) == *n
                }
                (_, Value::Null, Value::Null) => self.nulls_equal,
                (
                    ConflictExpression::Lower | ConflictExpression::Upper,
                    Value::Text(a),
                    Value::Text(b),
                ) => a.eq_ignore_ascii_case(b),
                _ => a == b,
            }
        })
    }
}

impl PreparedInsert {
    fn conflict_target<'a>(
        &self,
        catalog: &Catalog,
        target: &'a Table,
    ) -> std::borrow::Cow<'a, Table> {
        let owner = &self.target.name;
        if self.conflict.is_some()
            && catalog.partitioned(owner)
            && target
                .unique_indexes
                .iter()
                .any(|idx| !catalog.partition_index_valid(owner, &idx.name))
        {
            let mut valid = target.clone();
            valid
                .unique_indexes
                .retain(|idx| catalog.partition_index_valid(owner, &idx.name));
            std::borrow::Cow::Owned(valid)
        } else {
            std::borrow::Cow::Borrowed(target)
        }
    }

    fn conflict_key(
        &self,
        target: &Table,
        mut record: impl FnMut(&str),
    ) -> Result<Option<Arbiter>> {
        Ok(match self.conflict.as_deref() {
            Some(
                Conflict::Update(ConflictTarget::Constraint(name), ..)
                | Conflict::Ignore(ConflictTarget::Constraint(name), _),
            ) => {
                record(name);
                let unique = |columns: &[usize], nulls_equal| {
                    Some(Arbiter::Unique(vec![UniqueArbiter {
                        keys: columns
                            .iter()
                            .map(|&i| (i, ConflictExpression::Column))
                            .collect(),
                        nulls_equal,
                        predicate: None,
                    }]))
                };
                let exclusion = matches!(self.conflict.as_deref(), Some(Conflict::Update(..)))
                    && (target
                        .gist_indexes
                        .iter()
                        .any(|i| i.exclusion && &i.name == name)
                        || target.unique_indexes.iter().any(|i| {
                            i.constraint == Some(table_key::Kind::Exclusion) && &i.name == name
                        }));
                if exclusion {
                    return Err(SqlError::new(
                        "42809",
                        "ON CONFLICT DO UPDATE not supported with exclusion constraints",
                    ));
                }
                if let Some(pk) = target.primary_key.as_ref().filter(|pk| &pk.name == name) {
                    unique(&pk.columns, false)
                } else if let Some(index) = target
                    .unique_indexes
                    .iter()
                    .find(|i| i.constraint.is_some() && &i.name == name)
                {
                    unique(&index.columns, index.nulls_not_distinct)
                } else if let Some(i) = target
                    .gist_indexes
                    .iter()
                    .position(|i| i.exclusion && &i.name == name)
                {
                    Some(Arbiter::Gist(i))
                } else if target.constraint_oids.contains_key(name) {
                    return Err(SqlError::new(
                        "42809",
                        "constraint in ON CONFLICT clause has no associated index",
                    ));
                } else {
                    return Err(SqlError::new(
                        "42704",
                        format!(
                            r#"constraint "{name}" for table "{}" does not exist"#,
                            self.target.name
                        ),
                    ));
                }
            }
            Some(
                Conflict::Update(ConflictTarget::Keys(names, filter), ..)
                | Conflict::Ignore(ConflictTarget::Keys(names, filter), _),
            ) => {
                let mut key = Vec::new();
                let mut requirements = Vec::new();
                for term in names {
                    let name = &term.name;
                    let i = target
                        .columns
                        .iter()
                        .position(|c| &c.name == name)
                        .ok_or_else(|| {
                            let (alias, excluded) = match self.conflict.as_deref() {
                                Some(Conflict::Update(.., alias)) => {
                                    (alias.as_deref(), Some("excluded"))
                                }
                                Some(Conflict::Ignore(_, alias)) => (alias.as_deref(), None),
                                _ => (None, None),
                            };
                            let mut scope = Vec::new();
                            let target_name = alias.unwrap_or(&self.target.name);
                            for q in std::iter::once(target_name).chain(excluded) {
                                scope.extend(target.columns.iter().cloned().map(|mut c| {
                                    c.qualifier = Some(q.to_owned());
                                    c
                                }));
                            }
                            bind::column_hint::missing(&scope, None, None, name).at(term.position)
                        })?;
                    if matches!(
                        term.expression,
                        ConflictExpression::Lower | ConflictExpression::Upper
                    ) && !matches!(target.columns[i].ty, Type::Text | Type::Varchar(_))
                    {
                        return Err(SqlError::new(
                            "42883",
                            if term.expression == ConflictExpression::Upper {
                                "upper requires a text argument"
                            } else {
                                "lower requires a text argument"
                            },
                        ));
                    }
                    if matches!(term.expression, ConflictExpression::Coalesce(_))
                        && !matches!(target.columns[i].ty, Type::Int4 | Type::Int8)
                    {
                        return Err(SqlError::new(
                            "0A000",
                            "unsupported COALESCE inference type",
                        ));
                    }
                    let item = (i, term.expression);
                    if !key.contains(&item) {
                        key.push(item);
                    }
                    if term.c_collation || term.pattern {
                        requirements.push((i, term));
                    }
                }
                let inference = filter
                    .as_deref()
                    .map(|(expr, alias)| {
                        let mut columns = target.columns.clone();
                        for col in &mut columns {
                            col.qualifier =
                                Some(alias.as_ref().unwrap_or(&self.target.name).clone());
                        }
                        bind::boolean_expr(bind::bind(expr, &columns)?)
                    })
                    .transpose()?;
                let mut arbiters = Vec::new();
                if let Some(pk) = &target.primary_key
                    && requirements.is_empty()
                    && pk.columns.len() == key.len()
                    && pk
                        .columns
                        .iter()
                        .all(|&i| key.contains(&(i, ConflictExpression::Column)))
                {
                    record(&pk.name);
                    arbiters.push(UniqueArbiter {
                        keys: key.clone(),
                        nulls_equal: false,
                        predicate: None,
                    });
                }
                for index in &target.unique_indexes {
                    let expression = |pos| {
                        if let Some((_, n)) = index
                            .coalesce_keys
                            .as_deref()
                            .unwrap_or_default()
                            .iter()
                            .find(|(p, _)| *p == pos)
                        {
                            ConflictExpression::Coalesce(*n)
                        } else if index
                            .lower_keys
                            .as_deref()
                            .is_some_and(|v| v.contains(&pos))
                        {
                            ConflictExpression::Lower
                        } else if index
                            .upper_keys
                            .as_deref()
                            .is_some_and(|v| v.contains(&pos))
                        {
                            ConflictExpression::Upper
                        } else {
                            ConflictExpression::Column
                        }
                    };
                    if !index.invalid
                        && index.constraint != Some(table_key::Kind::Exclusion)
                        && index.md5_keys.is_none()
                        && index.date_keys.is_none()
                        && index.numeric_keys.is_none()
                        && index.concat_keys.is_none()
                        && index.columns.len() == key.len()
                        && key.iter().all(|&(column, expr)| {
                            index
                                .columns
                                .iter()
                                .enumerate()
                                .any(|(pos, &c)| column == c && expression(pos) == expr)
                        })
                        && requirements.iter().all(|(column, term)| {
                            index.columns.iter().enumerate().any(|(pos, c)| {
                                let has = |keys: &Option<Box<[usize]>>| {
                                    keys.as_deref().is_some_and(|keys| keys.contains(&pos))
                                };
                                c == column
                                    && term.expression == expression(pos)
                                    && (!term.c_collation || has(&index.c_collation))
                                    && (!term.pattern || has(&index.pattern_keys))
                            })
                        })
                    {
                        let predicate = index_predicate::Predicate::compile(
                            index.predicate.as_deref(),
                            &target.columns,
                        )?;
                        if predicate.implied_by(inference.as_ref()) {
                            record(&index.name);
                            arbiters.push(UniqueArbiter {
                                keys: key.clone(),
                                nulls_equal: index.nulls_not_distinct,
                                predicate: Some(predicate),
                            });
                        }
                    }
                }
                if arbiters.is_empty() {
                    return Err(SqlError::new(
                        "42P10",
                        "there is no unique or exclusion constraint matching the ON CONFLICT specification",
                    ));
                }
                Some(Arbiter::Unique(arbiters))
            }
            _ => None,
        })
    }

    fn conflict_update(
        &self,
        catalog: &Catalog,
        context: EvaluationContext,
    ) -> Result<Option<Mutation>> {
        Ok(match self.conflict.as_deref() {
            Some(Conflict::Update(_, assignments, filter, queries, alias)) => {
                if !queries.is_empty()
                    && (self.rows.len() != 1 || catalog.partitioned(&self.target.name))
                {
                    return Err(SqlError::new(
                        "0A000",
                        "conflict subqueries require one nonpartitioned VALUES row",
                    ));
                }
                let returning = self
                    .returning
                    .iter()
                    .map(|field| {
                        let Returned::Column(i) = *field else {
                            return Err(SqlError::new(
                                "0A000",
                                "system columns and records with conflict updates is unsupported",
                            ));
                        };
                        Ok((
                            Expr {
                                kind: ExprKind::Column(None, self.schema[i].0.clone()),
                                position: 1,
                            },
                            None,
                        ))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let stmt = Statement::Mutation(
                    self.target.clone(),
                    Some(assignments.clone()),
                    filter.clone(),
                    Box::new(MutationScope {
                        alias: alias.clone(),
                        returning,
                        ..Default::default()
                    }),
                    queries.clone(),
                );
                super::super::parser::validate_enum_references(&stmt, catalog.enum_types())?;
                let update = Mutation::prepare_conflict(
                    stmt,
                    catalog,
                    BindingContext {
                        conflict_order: &self.conflict_order,
                        ..context.into()
                    },
                )?;
                Some(update)
            }
            _ => None,
        })
    }

    pub(super) fn explain_conflict(
        &self,
        catalog: &Catalog,
        context: EvaluationContext,
        json: bool,
    ) -> Result<Output> {
        use crate::sql::regclass::quote;
        let target = table(catalog, &self.target)?;
        let update = self.conflict_update(catalog, context)?;
        let mut names = Vec::new();
        self.conflict_key(&self.conflict_target(catalog, target), |name| {
            names.push(name.to_owned())
        })?;
        let mut lines = Vec::new();
        let mut header = format!("Insert on {}", quote(&self.target.name));
        let alias = match self.conflict.as_deref() {
            Some(
                Conflict::Update(.., Some(name))
                | Conflict::Ignore(_, Some(name))
                | Conflict::Nothing(Some(name)),
            ) if self.view_name.is_none() => {
                header.push(' ');
                header.push_str(&quote(name));
                name.as_str()
            }
            _ => &self.target.name,
        };
        explain::node(&mut lines, 0, &header);
        let action = if update.is_some() {
            "UPDATE"
        } else {
            "NOTHING"
        };
        let subplan = update
            .as_ref()
            .map(|u| u.conflict_subplan(catalog, alias, context))
            .transpose()?
            .flatten();
        let filter = if subplan.is_some() {
            if json {
                return Err(explain::unsupported());
            }
            Some("EXISTS(SubPlan 1)".into())
        } else {
            update
                .as_ref()
                .map(|u| u.conflict_filter(alias))
                .transpose()?
                .flatten()
        };
        if json {
            if self.rows.len() != 1 {
                return Err(explain::unsupported());
            }
            return Ok(explain::conflict_json(
                &self.target.name,
                alias,
                action,
                &names,
                filter.as_deref(),
            ));
        }
        let names: Vec<_> = names.iter().map(|n| quote(n)).collect();
        explain::detail(&mut lines, 0, "Conflict Resolution", action);
        if !names.is_empty() {
            explain::detail(&mut lines, 0, "Conflict Arbiter Indexes", &names.join(", "));
        }
        if let Some(filter) = filter {
            explain::detail(&mut lines, 0, "Conflict Filter", &filter);
        }
        explain::node(
            &mut lines,
            1,
            if self.rows.len() == 1 {
                "Result"
            } else {
                "Values Scan on \"*VALUES*\""
            },
        );
        if let Some(plan) = subplan {
            lines.extend(plan);
        }
        Ok(explain::output(lines))
    }

    pub(in super::super) fn has_subqueries(&self) -> bool {
        self.queries.is_some()
    }

    pub(in super::super) fn with_conflict(mut self, conflict: Option<Box<Conflict>>) -> Self {
        let mut conflict = conflict;
        if let Some(name) = &self.view_name
            && let Some(action) = conflict.as_deref_mut()
        {
            let target = match action {
                Conflict::Update(target, .., alias) => {
                    alias.get_or_insert_with(|| name.clone());
                    Some(target)
                }
                Conflict::Ignore(target, _) => Some(target),
                Conflict::Nothing(_) => None,
            };
            if let Some(ConflictTarget::Keys(_, Some(filter))) = target {
                filter.1.get_or_insert_with(|| name.clone());
            }
        }
        self.conflict = conflict;
        self
    }

    pub(in super::super) fn prepare_copy(
        &mut self,
        options: &CopyOptions,
        file: bool,
        catalog: &Catalog,
        context: EvaluationContext,
    ) -> Result<()> {
        let filter = if let Some(filter) = &options.filter {
            let target = table(catalog, &self.target)?;
            if (0..target.columns.len()).any(|i| target.generation(i).is_some()) {
                return Err(SqlError::new(
                    "0A000",
                    "COPY WHERE on generated columns is unsupported",
                ));
            }
            let mut columns = target.columns.clone();
            for col in &mut columns {
                col.qualifier = Some(self.target.name.clone());
            }
            let predicate =
                bind::boolean_expr(bind::bind_with_context(filter, &columns, context.into())?)?;
            if bind::volatile(&predicate) {
                return Err(SqlError::new(
                    "0A000",
                    "volatile COPY filters are unsupported",
                ));
            }
            Some(predicate)
        } else {
            None
        };
        self.copy_from = Some(Box::new(CopyPlan {
            marker: options.marker.clone(),
            ignore: options.ignore,
            filter,
            progress: CopyProgress {
                file,
                ..Default::default()
            },
            ..Default::default()
        }));
        self.validate_copy_defaults(context)
    }

    pub(in super::super) fn copy_marker(&self) -> Option<String> {
        self.copy_from.as_ref()?.marker.clone()
    }

    pub(in super::super) fn copy_marked(&mut self, fields: Vec<(usize, usize)>, bytes: usize) {
        if let Some(plan) = self.copy_from.as_mut() {
            plan.marked = fields;
            plan.progress.bytes = bytes;
            if plan.progress.file {
                plan.progress.total = bytes;
            }
        }
    }

    pub(in super::super) fn validate_copy_defaults(
        &self,
        context: EvaluationContext,
    ) -> Result<()> {
        if self.schema.iter().any(|(_, ty)| *ty == Type::Regclass) {
            return Err(SqlError::new(
                "0A000",
                "COPY with regclass columns is not supported",
            ));
        }
        // PostgreSQL plans omitted-column defaults before entering COPY mode,
        // including constant-folding errors when no data rows will arrive.
        for (index, default) in &self.defaults {
            if !self.indexes.contains(index)
                || self.copy_from.as_ref().is_some_and(|p| p.marker.is_some())
            {
                default.validate_copy_planning(context)?;
            }
        }
        Ok(())
    }

    pub(in super::super) fn copy_target(&self) -> &str {
        &self.target.name
    }

    pub(in super::super) fn copy_columns(&self) -> impl Iterator<Item = &str> {
        self.indexes
            .iter()
            .map(|index| self.schema[*index].0.as_str())
    }

    pub(in super::super) fn copy_types(&self) -> Vec<Type> {
        self.indexes.iter().map(|&i| self.schema[i].1).collect()
    }

    pub(in super::super) fn copy_width(&self) -> usize {
        self.indexes.len()
    }

    #[cfg(test)]
    pub(in super::super) fn with_copy_rows(
        self,
        rows: Vec<Vec<Option<String>>>,
        catalog: &Catalog,
    ) -> Result<Self> {
        self.with_copy_rows_with_context(rows, catalog, EvaluationContext::default())
    }

    pub(in super::super) fn with_copy_rows_with_context(
        self,
        rows: Vec<Vec<Option<String>>>,
        catalog: &Catalog,
        context: EvaluationContext,
    ) -> Result<Self> {
        self.validate_schema(catalog)?;
        let columns = self
            .indexes
            .iter()
            .map(|index| self.schema[*index].0.clone().into())
            .collect();
        let mut copy = self.copy_from.unwrap_or_default();
        let mut markers = std::mem::take(&mut copy.marked).into_iter().peekable();
        let mut inputs = Vec::with_capacity(rows.len());
        let relations = catalog.relation_names();
        let conversion_context = context.with_relations(&relations);
        for (n, row) in rows.into_iter().enumerate() {
            if row.len() != self.indexes.len() {
                return Err(SqlError::new("22P04", "incorrect COPY input width"));
            }
            let mut expressions = Vec::with_capacity(row.len());
            let mut skip = false;
            for (column, field) in row.into_iter().enumerate() {
                let i = self.indexes[column];
                let kind = if markers.next_if_eq(&(n, column)).is_some() {
                    if !self.defaults.contains_key(&i)
                        && catalog.enum_types().row_default(self.schema[i].1).is_none()
                        && catalog
                            .enum_types()
                            .base
                            .default_literal(self.schema[i].1)
                            .is_none()
                    {
                        return Err(SqlError::new(
                            "22P04",
                            "unexpected default marker in COPY data",
                        )
                        .detail(format!(
                            "Column \"{}\" has no default value.",
                            self.schema[i].0
                        )));
                    }
                    ExprKind::Default
                } else {
                    let value = field.map_or(Value::Null, Value::Text);
                    if copy.ignore && value != Value::Null && !skip {
                        // Conversion failures are skippable. Defaults, constraints
                        // and expression errors run outside this handler.
                        let ty = self.schema[i].1;
                        match crate::sql::types::cast_context(
                            value,
                            Type::Unknown,
                            ty,
                            false,
                            conversion_context,
                        ) {
                            Ok(v) => ExprKind::Literal(v, ty),
                            Err(e) if e.code.starts_with("22") => {
                                skip = true;
                                continue;
                            }
                            Err(e) => return Err(e),
                        }
                    } else {
                        ExprKind::Literal(value, Type::Unknown)
                    }
                };
                expressions.push(Expr { position: 1, kind });
            }
            if skip {
                copy.progress.skipped += 1;
            } else {
                inputs.push(expressions);
            }
        }
        let mut plan = prepare_insert_with_context(
            self.target,
            Some(columns),
            inputs,
            catalog,
            &[],
            context.into(),
        )?;
        plan.copy_from = Some(copy);
        Ok(plan)
    }

    pub fn parameter_types(&self) -> &[Type] {
        &self.parameter_types
    }

    pub(in super::super) fn with_returning(
        mut self,
        names: &[crate::sql::parser::InsertReturn],
    ) -> Result<Self> {
        use crate::sql::parser::InsertReturn;
        for name in names {
            if self.view_name.is_some()
                && (matches!(name, InsertReturn::TableOid(_))
                    || matches!(name,InsertReturn::Column(n) if n=="ctid"))
            {
                return Err(SqlError::new(
                    "0A000",
                    "view system-column returns are unsupported",
                ));
            }
            match name {
                InsertReturn::Integer(value) => self.returning.push(Returned::Integer(*value)),
                InsertReturn::All => self
                    .returning
                    .extend((0..self.schema.len()).map(Returned::Column)),
                InsertReturn::TableOid(ty) => self.returning.push(Returned::TableOid(*ty)),
                InsertReturn::Column(name) if name == "ctid" => self.returning.push(Returned::Ctid),
                InsertReturn::Target(name)
                    if !self.schema.iter().any(|(column, _)| column == name) =>
                {
                    self.returning.push(Returned::Whole(name.clone()))
                }
                InsertReturn::Target(name) | InsertReturn::Column(name) => {
                    let index = self
                        .schema
                        .iter()
                        .position(|(column, _)| column == name)
                        .ok_or_else(|| {
                            SqlError::new("42703", format!(r#"column "{name}" does not exist"#))
                        })?;
                    self.returning.push(Returned::Column(index));
                }
            }
            if self.returning.len() > 128 {
                return Err(limit("RETURNING column limit exceeded"));
            }
        }
        Ok(self)
    }
    pub fn describe(&self) -> Vec<Column> {
        self.returning
            .iter()
            .map(|field| {
                let (name, ty) = match *field {
                    Returned::Integer(_) => ("?column?".to_owned(), Type::Int4),
                    Returned::Whole(ref name) => (name.clone(), Type::Record),
                    Returned::Column(i) => self.schema[i].clone(),
                    Returned::Ctid => return heap::system_column(None),
                    Returned::TableOid(ty) => ("tableoid".to_owned(), ty),
                };
                Column {
                    qualifier: None,
                    name,
                    ty,
                }
            })
            .collect()
    }

    #[cfg(test)]
    pub fn execute_with_parameters(
        self,
        catalog: &mut Catalog,
        values: &[Value],
    ) -> Result<Output> {
        self.execute_with_context(catalog, values, EvaluationContext::default())
    }

    pub fn execute_with_context(
        self,
        catalog: &mut Catalog,
        values: &[Value],
        context: EvaluationContext,
    ) -> Result<Output> {
        self.execute_with_sequence_access(catalog, values, context, &mut |local, id| {
            if local.temporary.is_some() {
                let (name, definition, current) = local
                    .sequence(id)
                    .ok_or_else(|| SqlError::new("42P01", "temporary sequence no longer exists"))?;
                let next = definition.next(name, current)?;
                local.set_sequence_state(id, next)?;
                return Ok(Value::Integer(next.last_value));
            }
            Err(SqlError::new(
                "0A000",
                "sequence defaults require session execution",
            ))
        })
    }

    pub(in super::super) fn execute_with_sequence_access(
        mut self,
        catalog: &mut Catalog,
        values: &[Value],
        context: EvaluationContext,
        allocate: &mut effects::Allocator<'_>,
    ) -> Result<Output> {
        parameters::validate(&self.parameter_types, values)?;
        self.validate_schema(catalog)?;
        let target = table(catalog, &self.target)?;
        if let Some(actor) = context.role_oid {
            if actor != 10 && self.view_name.is_some() {
                return Err(SqlError::new(
                    "0A000",
                    "view inserts as a switched role are unsupported",
                ));
            }
            if catalog.temporary.is_none() {
                catalog.check_insert_role(&self.target.name, actor)?;
            }
        }
        if self.returning.contains(&Returned::Ctid)
            && (self.conflict.is_some()
                || catalog.partitioned(&self.target.name)
                || !target.rules.is_empty()
                || !target.triggers.is_empty())
        {
            return Err(SqlError::new(
                "0A000",
                "RETURNING ctid requires a plain INSERT without rules, triggers or partition routing",
            ));
        }
        if self.copy_from.is_none()
            && rules::suppress(
                target,
                &self.target.name,
                rules::Event::Insert,
                !self.returning.is_empty(),
            )?
        {
            return Ok(Output::command("INSERT 0 0"));
        }
        let rewrite = self.copy_from.is_none() && target.rules.iter().any(|r| r.insert().is_some());
        if rewrite && (self.conflict.is_some() || context.role_oid.is_some_and(|role| role != 10)) {
            return Err(SqlError::new(
                "0A000",
                "unsupported INSERT rule execution context",
            ));
        }
        let start = target.rows.len();
        if self.conflict.is_none()
            && target.triggers.is_empty()
            && self.copy_from.as_ref().is_none_or(|c| c.filter.is_none())
            && self.rows.len() + self.projected.len()
                > MAX_TABLE_ROWS.saturating_sub(target.rows.len())
        {
            return Err(limit("table row limit exceeded"));
        }
        // All VALUES expressions see the pre-statement rows, including when
        // ON CONFLICT applies each proposed row to a private working copy.
        let snapshot;
        let plans;
        let inputs;
        let mut context = context;
        if let Some(queries) = self.queries.take() {
            snapshot = catalog.clone();
            plans = queries.plans(&snapshot, &self.parameter_types)?;
            inputs = membership::Inputs::new(&plans, context.memberships);
            context.memberships = Some(&inputs);
        }
        let relations = catalog.relation_names();
        let context = context.with_relations(&relations);
        effects::preflight(&self.rows, values, context)?;
        let transition = matches!(self.conflict.as_deref(), Some(Conflict::Update(..)))
            && triggers::has_transition(target);
        if self.conflict.is_some() && self.rows.len() > 1 || transition {
            if !triggers::only_transitions(target) {
                return Err(SqlError::new(
                    "0A000",
                    "multi-row ON CONFLICT requires a table without triggers",
                ));
            }
            // Each input can require rebuilding the target indexes.
            if self.rows.len() > 256
                || self.rows.len().saturating_mul(target.rows.len()) > MAX_TABLE_ROWS
            {
                return Err(limit("ON CONFLICT batch work limit exceeded"));
            }
            return self.execute_conflict_batch(catalog, values, context, allocate);
        }
        if !rewrite && !triggers::has_statement(target) {
            return self.execute_validated(
                catalog,
                values,
                context,
                allocate,
                &mut InsertState::default(),
            );
        }
        if self.conflict.is_some() || context.role_oid.is_some_and(|role| role != 10) {
            return Err(SqlError::new(
                "0A000",
                "unsupported statement trigger execution context",
            ));
        }
        let name = self.target.name.clone();
        // The statement and any work observed by its triggers publish together.
        let mut candidate = catalog.clone();
        let mut state = InsertState::default();
        let output =
            self.execute_validated(&mut candidate, values, context, allocate, &mut state)?;
        if rewrite {
            rules::apply(&mut candidate, &name, start, context)?;
        } else {
            triggers::after_statement(&candidate, &name, state.progress, context)?;
        }
        *catalog = candidate;
        Ok(output)
    }

    pub fn validate_schema(&self, catalog: &Catalog) -> Result<()> {
        for step in self.assignments.iter().flat_map(|a| &a.path) {
            if let path::Step::Index(_, expr) = step {
                bind::validate_enum_references(expr, catalog.enum_types())?;
            }
        }
        for expr in self.rows.iter().flatten() {
            bind::validate_enum_references(expr, catalog.enum_types())?;
        }
        for ty in &self.parameter_types {
            if !catalog.enum_type_valid(*ty) {
                return Err(SqlError::new(
                    "42704",
                    "prepared enum parameter type no longer exists",
                ));
            }
        }
        super::super::regclass::validate_targets(
            &self.regclass_targets,
            &catalog.relation_names(),
        )?;
        require_writable(&self.target)?;
        let target = table(catalog, &self.target)?;
        let replaced = catalog.relation_oids.get(&self.target.name).copied() != self.target_oid;
        if (replaced
            && (target.not_null != self.not_null || target.not_null_names != self.not_null_names))
            || target.checks != self.checks
            || target.defaults != self.defaults
            || target.columns.len() != self.schema.len()
            || target
                .columns
                .iter()
                .zip(&self.schema)
                .any(|(column, (name, ty))| column.name != *name || column.ty != *ty)
        {
            return Err(SqlError::new(
                "0A000",
                "prepared INSERT target schema changed; prepare the statement again",
            ));
        }
        Ok(())
    }

    fn execute_conflict_batch(
        mut self,
        catalog: &mut Catalog,
        values: &[Value],
        context: EvaluationContext,
        allocate: &mut effects::Allocator<'_>,
    ) -> Result<Output> {
        // Reuse single-row constraint checks against the effects of earlier
        // inputs. Publish only if all rows and RETURNING projections succeed.
        let mut candidate = catalog.clone();
        let mut state = InsertState::default();
        let mut output = Output::command("");
        output.columns = self.describe();
        output.relations = catalog.relation_names();
        let mut retained = 0;
        for row in std::mem::take(&mut self.rows) {
            context.check_timeout()?;
            let mut plan = self.clone();
            plan.rows.push(row);
            let result =
                plan.execute_validated(&mut candidate, values, context, allocate, &mut state)?;
            for returned in result.rows {
                for value in &returned {
                    retained = budget(retained, value.bytes() + std::mem::size_of::<Value>())?;
                }
                output.rows.push(returned);
            }
        }
        if matches!(self.conflict.as_deref(), Some(Conflict::Update(..)))
            && triggers::has_transition(&candidate.tables[&self.target.name])
        {
            // The first updated row in each leaf may have the same physical
            // slot. Preserve command order and the named target descriptor.
            let mut changed = Vec::with_capacity(state.updated.len());
            for (leaf, slot) in state.updated {
                let table = &candidate.tables[&leaf];
                let row = self
                    .schema
                    .iter()
                    .map(|(name, _)| {
                        let i = table
                            .columns
                            .iter()
                            .position(|c| c.name == *name)
                            .ok_or_else(|| limit("missing transition attribute"))?;
                        let value = &table.rows[slot][i];
                        retained = budget(retained, value.bytes() + std::mem::size_of::<Value>())?;
                        Ok(value.clone())
                    })
                    .collect::<Result<Vec<_>>>()?;
                changed.push(row);
            }
            triggers::after_update(&candidate, &self.target.name, &changed, context)?;
        }
        output.tag = format!("INSERT 0 {}", state.affected.len());
        *catalog = candidate;
        Ok(output)
    }

    fn execute_validated(
        mut self,
        catalog: &mut Catalog,
        values: &[Value],
        context: EvaluationContext,
        allocate: &mut effects::Allocator<'_>,
        state: &mut InsertState,
    ) -> Result<Output> {
        let relations = catalog.relation_names();
        let exclusion_context = context;
        let context = context.with_relations(&relations);
        for value in values {
            if matches!(value,Value::Enum(v) if !super::super::enums::valid_value(v,&relations.enums))
            {
                return Err(SqlError::new("22P02", "invalid enum parameter identity"));
            }
        }
        if catalog
            .tables
            .values()
            .any(|table| table.rows.bytes() > MAX_BYTES)
        {
            return Err(limit("stored catalog exceeds memory budget"));
        }
        let mut bytes: usize = catalog.bounded_metadata_bytes()?
            + catalog.ownership_bytes()
            + catalog.relation_oid_bytes()
            + catalog
                .sequences
                .iter()
                .map(|(name, definition)| definition.bytes(name))
                .sum::<usize>()
            + catalog
                .tables
                .values()
                .flat_map(|t| t.defaults.values())
                .map(defaults::StoredDefault::bytes)
                .sum::<usize>()
            + catalog
                .tables
                .values()
                .map(|t| t.rows.bytes())
                .sum::<usize>();
        let initial_bytes = bytes;
        let mut staged = Vec::with_capacity(self.rows.len());
        let target = table(catalog, &self.target)?;
        let has_triggers = !target.triggers.is_empty();
        let remaining = MAX_TABLE_ROWS.saturating_sub(target.rows.len());
        let not_null = target.not_null.clone();
        if self.conflict.is_some()
            && (target.primary_key.as_ref().is_some_and(|key| key.deferred)
                || target.constraint_oids.values().any(|id| id.deferrable))
        {
            return Err(SqlError::new(
                "55000",
                "ON CONFLICT does not support deferrable unique constraints/exclusion constraints as arbiters",
            ));
        }
        let conflict_update = self.conflict_update(catalog, context)?;
        let arbiter = self.conflict_key(&self.conflict_target(catalog, target), |_| {})?;
        let generation = generated::Plan::compile(&target.columns, &target.defaults)?;
        let mut keys = UniqueKeys::new(target, false)?;
        let columns = self.describe();
        let prepared = self.rows.into_iter().map(|input| (input, Vec::new()));
        let projected = self.projected.into_iter().map(|row| (Vec::new(), row));
        let staged_result = (|| -> Result<Option<Output>> {
            for (input, mut row) in prepared.chain(projected) {
                let before_row = bytes;
                if input.is_empty() {
                    for (expr, assignment) in self
                        .projected_defaults
                        .iter()
                        .zip(&self.assignments[self.written..])
                    {
                        row[assignment.index] =
                            effects::evaluate(expr, catalog, values, context, allocate)?;
                    }
                    for value in &row {
                        bytes = catalog_budget(bytes, value.bytes())?;
                    }
                } else {
                    // Count NULL placeholders before allocating, then replace their charge per field.
                    bytes = catalog_budget(bytes, self.schema.len() * Value::Null.bytes())?;
                    row = vec![Value::Null; self.schema.len()];
                    for index in &self.evaluation_order {
                        let expr = &input[*index];
                        let value = effects::evaluate(expr, catalog, values, context, allocate)?;
                        let assignment = &self.assignments[*index];
                        let target = &mut row[assignment.index];
                        let old = target.bytes();
                        path::assign(target, &assignment.path, value, values, context)?;
                        bytes = catalog_budget(bytes - old, target.bytes())?;
                    }
                }
                // A domain may require several fields at once. Validate after
                // all paths have been applied, before triggers or constraints.
                for ((_, ty), value) in self.schema.iter().zip(&row) {
                    crate::sql::domains::check_container(*ty, value, catalog.enum_types())?;
                }
                if let Some(copy) = &mut self.copy_from {
                    if let Some(filter) = &copy.filter {
                        if bind::evaluate(filter, &row, &[], context)? != Value::Bool(true) {
                            copy.progress.excluded += 1;
                            bytes = before_row;
                            continue;
                        }
                    }
                }
                if has_triggers {
                    let target = table(catalog, &self.target)?;
                    if !triggers::retain(catalog, target, &mut row, context, None, "INSERT", false)?
                    {
                        bytes = before_row;
                        continue;
                    }
                    bytes = before_row;
                    for value in &row {
                        bytes = catalog_budget(bytes, value.bytes())?;
                    }
                    if self.conflict.is_none() && staged.len() >= remaining {
                        return Err(limit("table row limit exceeded"));
                    }
                }
                generation.project(&mut row, false)?;
                let describe_failure = |mut error: SqlError| {
                    if matches!(error.code, "23502" | "23514") {
                        error.detail = catalog.insert_detail(
                            &self.target.name,
                            context.role_oid,
                            &self.indexes[..self.written],
                            &row,
                        );
                    }
                    error
                };
                if !catalog.partitioned(&self.target.name) {
                    for index in &not_null {
                        if row[*index] == Value::Null {
                            return Err(describe_failure(SqlError::new(
                                "23502",
                                format!(
                                    r#"null value in column "{}" of relation "{}" violates not-null constraint"#,
                                    self.schema[*index].0, self.target.name
                                ),
                            )));
                        }
                    }
                    checks::enforce(&self.check_plan, &row, &self.target.name)
                        .map_err(describe_failure)?;
                }
                catalog
                    .check_partition_leaf(&self.target.name, &row)
                    .map_err(describe_failure)?;
                if catalog.partitioned(&self.target.name) {
                    if let Some(conflict) = &self.conflict {
                        if matches!(
                            conflict.as_ref(),
                            Conflict::Ignore(ConflictTarget::Constraint(_), _)
                                | Conflict::Update(ConflictTarget::Constraint(_), ..)
                        ) {
                            return Err(SqlError::new(
                                "0A000",
                                "named conflict constraints on partitioned tables are unsupported",
                            ));
                        }
                        // The parent determines whether the requested arbiter is legal.
                        // Probe and modify only the selected leaf, preserving the target
                        // qualifier and logical RETURNING order across layout changes.
                        let (name, physical) = catalog.conflict_destination(
                            &self.target.name,
                            row,
                            context.role_oid,
                        )?;
                        let leaf = &catalog.tables[&name];
                        let inputs = physical
                            .into_iter()
                            .zip(&leaf.columns)
                            .map(|(value, col)| Expr {
                                kind: ExprKind::Literal(value, col.ty),
                                position: 1,
                            })
                            .collect();
                        let mut conflict = conflict.clone();
                        if let Conflict::Update(.., alias) = conflict.as_mut() {
                            alias.get_or_insert_with(|| self.target.name.clone());
                        }
                        let mut plan = prepare_insert_with_context(
                            RelationName {
                                name: name.clone(),
                                ..self.target.clone()
                            },
                            None,
                            vec![inputs],
                            catalog,
                            &[],
                            context.into(),
                        )?
                        .with_conflict(Some(conflict));
                        // A routed conflict still exposes the logical target and
                        // EXCLUDED records in target order. Their bound column
                        // references point into the physical leaf row.
                        plan.conflict_order = self
                            .schema
                            .iter()
                            .map(|(name, _)| {
                                leaf.columns
                                    .iter()
                                    .position(|col| col.name == *name)
                                    .ok_or_else(|| limit("missing partition conflict column"))
                            })
                            .collect::<Result<Vec<_>>>()?;
                        for field in &self.returning {
                            plan.returning.push(match field {
                                Returned::Column(i) => Returned::Column(plan.conflict_order[*i]),
                                Returned::Whole(_) => {
                                    return Err(SqlError::new(
                                        "0A000",
                                        "whole-row projection on routed ON CONFLICT is unsupported",
                                    ));
                                }
                                _ => field.clone(),
                            });
                        }
                        return plan
                            .execute_validated(catalog, &[], context, allocate, state)
                            .map(Some);
                    }
                }
                if let Some(arbiter) = &arbiter {
                    let target = table(catalog, &self.target)?;
                    let existing = match arbiter {
                        Arbiter::Unique(indexes) => {
                            // Inference is a planning condition. Only the stored predicate
                            // determines which rows participate in uniqueness checks.
                            let mut found = None;
                            'probe: for index in indexes {
                                if let Some(predicate) = &index.predicate
                                    && !predicate.matches(&row)?
                                {
                                    continue;
                                }
                                for (slot, old) in target.rows.iter().enumerate() {
                                    if !index.matches(old, &row) {
                                        continue;
                                    }
                                    if let Some(predicate) = &index.predicate
                                        && !predicate.matches(old)?
                                    {
                                        continue;
                                    }
                                    found = Some(slot);
                                    break 'probe;
                                }
                            }
                            found
                        }
                        Arbiter::Gist(i) => {
                            if target.gist_indexes[*i].conflicts(target, &row, exclusion_context)? {
                                bytes = before_row;
                                continue;
                            }
                            None
                        }
                    };
                    if let Some(i) = existing {
                        let Some(update) = &conflict_update else {
                            bytes = before_row;
                            continue;
                        };
                        if state
                            .affected
                            .contains(&(self.target_oid.unwrap_or_default(), i))
                        {
                            return Err(SqlError::new("21000",
                                "ON CONFLICT DO UPDATE command cannot affect row a second time")
                                .hint("Ensure that no rows proposed for insertion within the same command have duplicate constrained values."));
                        }
                        let (output, changed) =
                            update.execute_matching(catalog, values, context, Some((i, row)))?;
                        if changed != 0 {
                            let last = table(catalog, &self.target)?.rows.len() - 1;
                            state.replaced(
                                self.target_oid.unwrap_or_default(),
                                &self.target.name,
                                i,
                                last,
                            );
                        }
                        return Ok(Some(output));
                    }
                }
                if let Err(error) = keys.insert(&row) {
                    if matches!(self.conflict.as_deref(), Some(Conflict::Nothing(_)))
                        && error.code == "23505"
                    {
                        continue;
                    }
                    return Err(error);
                }
                if staged.len() >= remaining {
                    return Err(limit("table row limit exceeded"));
                }
                if !self.returning.is_empty() {
                    if let Some(tx) = context.txid {
                        tx.returning_row();
                    }
                }
                if self.conflict.is_some() {
                    state.affected.push((
                        self.target_oid.unwrap_or_default(),
                        table(catalog, &self.target)?.rows.len(),
                    ));
                }
                table(catalog, &self.target)?.check_plain_width(&row)?;
                staged.push(row);
            }
            foreign_key::enforce(catalog, &self.target.name, &staged, true)?;
            if has_triggers {
                let target = table(catalog, &self.target)?;
                if triggers::has_after(target) {
                    for row in &mut staged {
                        triggers::retain(catalog, target, row, context, None, "INSERT", true)?;
                    }
                }
            }
            Ok(None)
        })();
        match staged_result {
            Ok(Some(output)) => return Ok(output),
            Ok(None) => (),
            Err(error) => {
                // A failed temporary write leaves line pointers for preceding
                // tuples, though none of those tuples become visible.
                if !staged.is_empty() && catalog.temporary.is_some() {
                    let t = catalog.tables.get_mut(&self.target.name).unwrap();
                    let mut layout = t.layout().into_owned();
                    for row in &staged {
                        layout.allocate(&t.columns, row, t.options.as_deref());
                    }
                    t.heap = Some(Box::new(layout));
                }
                return Err(error);
            }
        }
        if let (Some(copy), Some(identity)) = (&self.copy_from, context.txid) {
            let skipped = copy.progress.skipped;
            if skipped > 0 {
                let words = if skipped == 1 { "row was" } else { "rows were" };
                identity.notice(&format!(
                    "{skipped} {words} skipped due to data type incompatibility"
                ))?;
            }
        }
        let mut output = Output::command("");
        if !self.returning.is_empty() {
            output.columns = columns;
            let mut retained = 0;
            let destination = table(catalog, &self.target)?;
            let mut layout = self
                .returning
                .contains(&Returned::Ctid)
                .then(|| destination.layout().into_owned());
            for row in &mut staged {
                // Use the same heap allocator and stored row image as publication.
                let tid = layout.as_mut().map(|heap| {
                    heap.allocate(&destination.columns, row, destination.options.as_deref())
                });
                generation.project(row, true)?;
                let mut projected = Vec::with_capacity(self.returning.len());
                for field in &self.returning {
                    let value = match *field {
                        Returned::Integer(value) => Value::Integer(value.into()),
                        Returned::Whole(_) => crate::sql::record::build(
                            self.schema
                                .iter()
                                .zip(row.iter())
                                .map(|((_, ty), value)| Ok((*ty, value.clone()))),
                            context,
                        )?,
                        Returned::Column(i) => row[i].clone(),
                        Returned::Ctid => {
                            let (block, offset) = tid.expect("requested tuple location");
                            Value::Tid(block, offset)
                        }
                        Returned::TableOid(ty) => {
                            returned_oid(ty, self.target_oid.unwrap_or_default())
                        }
                    };
                    retained = budget(retained, value.bytes() + std::mem::size_of::<Value>())?;
                    projected.push(value);
                }
                generation.clear_virtual(row);
                output.rows.push(projected);
            }
        }
        let count = if !staged.is_empty() && catalog.partitioned(&self.target.name) {
            let (count, oids) = catalog.route_rows(
                (&self.target.name, &self.indexes[..self.written]),
                &self.target.name,
                std::mem::take(&mut staged),
                context,
                !self.returning.is_empty(),
                self.returning
                    .iter()
                    .any(|field| matches!(field, Returned::Whole(_) | Returned::Column(_))),
            )?;
            let mut destinations = oids.into_iter();
            output.rows.retain_mut(|row| {
                let oid = destinations.next().expect("routed row location");
                if oid == 0 {
                    return false;
                }
                for (value, field) in row.iter_mut().zip(&self.returning) {
                    if let Returned::TableOid(ty) = *field {
                        *value = returned_oid(ty, oid);
                    }
                }
                true
            });
            count
        } else {
            staged.len()
        };
        state.progress = self
            .copy_from
            .as_ref()
            .map(|copy| (copy.progress.clone(), count));
        output.tag = if self.copy_from.is_some() {
            format!("COPY {count}")
        } else {
            format!("INSERT 0 {count}")
        };
        if !self.returning.is_empty() {
            output.relations = relations;
        }
        if staged.is_empty() {
            return Ok(output);
        }
        let table = catalog
            .tables
            .get_mut(&self.target.name)
            .ok_or_else(|| SqlError::new("XX000", "validated INSERT target disappeared"))?;
        budget(table.rows.bytes(), bytes - initial_bytes)?;
        let mut available = MAX_CATALOG_BYTES - bytes;
        let ordered = ordered_index::stage(table, &staged, &mut available)?;
        let brin = brin::stage(table, &staged, &mut available)?;
        for idx in &table.gist_indexes {
            let extra = idx.bytes(table.rows.len() + staged.len()) - idx.bytes(table.rows.len());
            available = available
                .checked_sub(extra)
                .ok_or_else(|| limit("GiST tree budget exceeded"))?;
            if let Some(offset) = idx.range_offset {
                for row in &staged {
                    gist::range::expression_value(&row[idx.column], offset)?;
                }
            }
            if idx.exclusion {
                let mut candidate = table.clone();
                candidate.rows.extend(staged.clone());
                idx.check_append(&candidate, table.rows.len(), exclusion_context)?;
            }
        }
        let new_layout = (table.heap.is_none() && table.tracks_storage() && !staged.is_empty())
            .then(|| Box::new(table.layout().into_owned()));
        if table.heap.is_some() || new_layout.is_some() {
            // An append can close at most one reserved page per input row.
            let per_row = if table
                .options
                .as_deref()
                .is_some_and(|s| s.fillfactor() < 100)
            {
                8 + 64
            } else {
                8
            };
            available = available
                .checked_sub(
                    staged.len() * per_row + new_layout.as_deref().map_or(0, heap::Layout::bytes),
                )
                .ok_or_else(|| limit("tuple directory memory limit exceeded"))?;
        }
        gin_array::append(table, &staged, available)?;
        for idx in &mut table.gist_indexes {
            idx.invalidate();
        }
        table.brin_indexes = brin;
        if new_layout.is_some() {
            table.heap = new_layout;
        }
        if let Some(heap) = &mut table.heap {
            heap.append(&table.columns, &staged, table.options.as_deref())
        }
        table.rows.extend(staged);
        ordered_index::publish(table, ordered);
        Ok(output)
    }
}

pub(super) struct UniqueKeys {
    primary: Option<primary_key::Keys>,
    indexes: Vec<(index_predicate::Predicate, primary_key::Keys)>,
    retained: usize,
}

impl UniqueKeys {
    pub(super) fn new(target: &Table, replacing: bool) -> Result<Self> {
        let keys = target
            .primary_key
            .as_ref()
            .filter(|key| !(key.deferred || replacing && target.deferrable(&key.name)))
            .map(|definition| {
                let mut keys = primary_key::Keys::primary(definition, target)?;
                for row in &target.rows {
                    keys.insert(row)?;
                }
                Ok::<_, SqlError>(keys)
            })
            .transpose()?;
        let mut retained_keys = keys.as_ref().map_or(0, primary_key::Keys::bytes);
        let mut indexes = Vec::with_capacity(target.unique_indexes.len());
        for index in &target.unique_indexes {
            if index.invalid || replacing && target.deferrable(&index.name) {
                continue;
            }
            let (predicate, keys) = index.keys(target)?;
            retained_keys = budget(retained_keys, keys.bytes())?;
            indexes.push((predicate, keys));
        }
        Ok(Self {
            primary: keys,
            indexes,
            retained: retained_keys,
        })
    }

    pub(super) fn insert(&mut self, row: &[Value]) -> Result<()> {
        if let Some(keys) = &mut self.primary {
            keys.insert_budgeted(row, &mut self.retained)?;
        }
        for (predicate, keys) in &mut self.indexes {
            if predicate.matches(row)? {
                keys.insert_budgeted(row, &mut self.retained)?;
            }
        }
        Ok(())
    }

    // Non-deferrable unique indexes check each replacement while later rows
    // still occupy their original keys.
    pub(super) fn replace(&mut self, old: &[Value], new: &[Value]) -> Result<()> {
        if let Some(keys) = &mut self.primary {
            keys.remove(old, &mut self.retained)?;
        }
        for (predicate, keys) in &mut self.indexes {
            if predicate.matches(old)? {
                keys.remove(old, &mut self.retained)?;
            }
        }
        self.insert(new)
    }
}

pub(super) fn catalog_budget(bytes: usize, additional: usize) -> Result<usize> {
    bytes
        .checked_add(additional)
        .filter(|total| *total <= MAX_CATALOG_BYTES)
        .ok_or_else(|| limit("volatile catalog memory limit exceeded"))
}

pub(super) fn budget(bytes: usize, additional: usize) -> Result<usize> {
    bytes
        .checked_add(additional)
        .filter(|total| *total <= MAX_BYTES)
        .ok_or_else(|| limit("volatile catalog memory limit exceeded"))
}

#[derive(Clone)]
pub(crate) struct PreparedUtility {
    statement: Statement,
    columns: Vec<Column>,
}

pub(in super::super) fn prepare_utility(statement: Statement) -> Result<PreparedUtility> {
    if let Statement::Drop(names, ..)
    | Statement::Truncate(names, _)
    | Statement::DropIndex(names, _) = &statement
    {
        for name in names {
            require_writable(name)?;
        }
    }
    if let Statement::Create(name, ..)
    | Statement::CreateAs(name, ..)
    | Statement::CreateView(name, ..)
    | Statement::Materialized(name, ..)
    | Statement::DropView(name, _)
    | Statement::NullConstraint(name, ..)
    | Statement::SetPersistence(name, ..)
    | Statement::ClusterMark(name, ..)
    | Statement::ReplicaIdentity(name, ..)
    | Statement::AlterNotNull(name, ..)
    | Statement::AlterDefault(name, _, _)
    | Statement::AddForeignKey(name, ..)
    | Statement::AddCheck(name, ..)
    | Statement::AddKey(name, ..)
    | Statement::AddPrimaryKey(name, ..)
    | Statement::CreateIndex(_, name, ..)
    | Statement::ColumnStorage(name, ..)
    | Statement::SetAccessMethod(name, ..)
    | Statement::StorageOptions(name, ..)
    | Statement::ChangeColumn(name, ..)
    | Statement::DropConstraint(name, _)
    | Statement::AlterSequenceOwner(name, _)
    | Statement::CreateSequence(name, _)
    | Statement::DropSequence(name) = &statement
    {
        require_writable(name)?;
    }
    let columns =
        if let Statement::Setting(super::super::settings::SettingsCommand::Show { name }) =
            &statement
        {
            vec![Column {
                qualifier: None,
                name: super::super::settings::Settings::canonical_name(name)?.into(),
                ty: Type::Text,
            }]
        } else {
            Vec::new()
        };
    match statement {
        Statement::ConditionalDrop(inner, _) if matches!(*inner, Statement::UnresolvedDrop(_)) => {
            Err(SqlError::new(
                "0A000",
                "cannot prepare a drop with unresolved argument types",
            ))
        }
        Statement::ConditionalDrop(..)
        | Statement::Create(..)
        | Statement::CreateAs(..)
        | Statement::CreateView(..)
        | Statement::Materialized(..)
        | Statement::DropView(..)
        | Statement::CommentIndex(..)
        | Statement::CommentStatistics(..)
        | Statement::CommentConstraint(..)
        | Statement::CommentView(..)
        | Statement::Administration(..)
        | Statement::LoginEvent(..)
        | Statement::CreateSchema(..)
        | Statement::Statistics(..)
        | Statement::CreateHashClass(..)
        | Statement::CreateFunction(..)
        | Statement::AggregateDdl(..)
        | Statement::DropRoutine(..)
        | Statement::Call(..)
        | Statement::CreateTrigger(..)
        | Statement::Collation(..)
        | Statement::WriteRule(..)
        | Statement::DropTrigger(..)
        | Statement::CreateExtension(..)
        | Statement::CommentExtension(..)
        | Statement::CommentRelation(..)
        | Statement::ChangeEnum(..)
        | Statement::AddEnumValue(_)
        | Statement::CastDdl(_)
        | Statement::CreateEnum(..)
        | Statement::CreateRange(..)
        | Statement::NullConstraint(..)
        | Statement::SetPersistence(..)
        | Statement::ClusterMark(..)
        | Statement::ReplicaIdentity(..)
        | Statement::AlterNotNull(..)
        | Statement::AlterDefault(..)
        | Statement::AddForeignKey(..)
        | Statement::AddCheck(..)
        | Statement::AddKey(..)
        | Statement::AddPrimaryKey(..)
        | Statement::CreateIndex(..)
        | Statement::DropIndex(..)
        | Statement::DatabaseAcl(..)
        | Statement::CatalogOptions(..)
        | Statement::ColumnStorage(..)
        | Statement::SetAccessMethod(..)
        | Statement::StorageOptions(..)
        | Statement::ChangeColumn(..)
        | Statement::DropConstraint(..)
        | Statement::AlterSequenceOwner(..)
        | Statement::Truncate(..)
        | Statement::Checkpoint
        | Statement::Drop(..)
        | Statement::CreateSequence(..)
        | Statement::DropSequence(..)
        | Statement::LockTable(..)
        | Statement::DetachPartition(..)
        | Statement::AttachPartition(..)
        | Statement::AttachIndex(..)
        | Statement::IndexColumn(..)
        | Statement::GinOptions(..)
        | Statement::HashMaintenance(..)
        | Statement::Rewrite(..)
        | Statement::ReindexScope(..)
        | Statement::ReindexTable(..)
        | Statement::ReindexIndex(_)
        | Statement::Vacuum(..)
        | Statement::Savepoint(_)
        | Statement::Release(_)
        | Statement::RollbackTo(_)
        | Statement::Begin(..)
        | Statement::PrepareTransaction
        | Statement::Commit
        | Statement::Rollback
        | Statement::Empty
        | Statement::Cursor(_)
        | Statement::Load(_)
        | Statement::Notify(_)
        | Statement::Setting(_) => Ok(PreparedUtility { statement, columns }),
        _ => Err(SqlError::new(
            "0A000",
            "statement is not a supported utility",
        )),
    }
}

impl PreparedUtility {
    pub fn describe(&self) -> Vec<Column> {
        self.columns.clone()
    }

    pub fn into_statement(self) -> Statement {
        self.statement
    }
}
