use super::*;
mod analyze;
mod bitmap;
mod boolean;
mod correlated_integer;
mod covering;
pub(super) mod dependent;
mod disjunction;
mod grouped_or;
pub(super) mod ordered;
mod pattern;
mod regex;
use crate::sql::{order::Key, regclass::quote};

struct Index<'a> {
    name: &'a str,
    column: usize,
    access: Access<'a>,
}

enum Access<'a> {
    Primary,
    Ordinary(&'a ordered_index::Definition),
    Unique,
    Pattern(&'a ordered_index::Definition),
    Gin(&'a gin_array::Definition),
    Hash(&'a gin_array::Definition),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Scalar<'a> {
    Min,
    Integer(i64),
    Bpchar(&'a str),
    Interval(i128),
    Enum(&'a crate::sql::enums::EnumValue),
    Uuid(&'a crate::sql::uuid::Uuid),
    Inet(crate::sql::inet::Inet),
    Range(&'a crate::sql::ranges::Range),
    MultiRange(&'a [Value]),
    Hash(&'a Value),
    Null,
}

// The second component means immediately after this value. A half-open
// interval then handles strict bounds, duplicates and both integer extrema.
type Endpoint<'a> = (Scalar<'a>, bool);

pub(super) struct Plan<'a> {
    table: &'a Table,
    name: &'a str,
    index: Option<Index<'a>>,
    network: Option<(usize, bool, crate::sql::inet::Inet)>,
    direction: Option<bool>,
    covering: bool,
    locking: bool,
    bitmap: bool,
    count_rows: bool,
    distinct_limit: bool,
    ordered_unique: bool,
    dependent_exists: bool,
    circle: Option<gist::expression::Scan<'a>>,
    spatial: Option<gist::Probe<'a>>,
    dependent: Option<dependent::Target<'a>>,
    correlated_integer: Option<correlated_integer::Scan<'a>>,
    regex: Option<regex::Probe<'a>>,
    range: Option<gist::range::Scan<'a>>,
    window: bool,
    spatial_order: Option<&'a Bound>,
    brin: Option<brin::Probe<'a>>,
    grouped_or: Option<grouped_or::Scan<'a>>,
    pair: Option<bitmap::Pair<'a>>,
    disjunction: Option<disjunction::Scan<'a>>,
    nested_bitmap: Option<bitmap::tree::Tree<'a>>,
    composite: Option<covering::Scan<'a>>,
    boolean: Option<boolean::Scan<'a>>,
    ordered_key: Option<&'a ordered_index::Definition>,
    disabled: bool,
    bounds: (Endpoint<'a>, Endpoint<'a>),
    conditions: Vec<&'a Bound>,
    filters: Vec<&'a Bound>,
    rechecks: Vec<&'a Bound>,
}

pub(super) fn clauses<'a>(expr: &'a Bound, terms: &mut Vec<&'a Bound>) {
    fn null_branch(expr: &Bound) -> bool {
        match &expr.kind {
            Kind::Binary(op, a, b) if op == "and" => null_branch(a) && null_branch(b),
            Kind::Binary(op, a, b) if op == "=" && matches!(a.kind, Kind::Column(_)) => {
                matches!(b.kind, Kind::Literal(Value::Null))
                    || matches!(&b.kind,Kind::Cast(inner,_) if matches!(inner.kind,Kind::Literal(Value::Null)))
            }
            _ => false,
        }
    }
    if let Kind::Binary(op, a, b) = &expr.kind {
        // WHERE rejects both false and unknown. Preserve three-valued
        // logic in projections by simplifying only the filter clauses.
        if op == "or" && null_branch(a) {
            return clauses(b, terms);
        }
        if op == "or" && null_branch(b) {
            return clauses(a, terms);
        }
        if op == "and" {
            clauses(a, terms);
            clauses(b, terms);
            return;
        }
    }
    terms.push(expr);
}

// A conjunction fixing every projected integer column can yield at most
// one distinct row. Equality under OR, casts and expressions are not proofs.
pub(super) fn single_value(query: &PreparedSelect<'_>) -> bool {
    if query.window.is_some()
        || !query.order.is_empty()
        || !query.aggregates.is_empty()
        || query.distinct_on.is_some()
    {
        return false;
    }
    let Some(filter) = &query.filter else {
        return false;
    };
    let mut terms = Vec::new();
    clauses(filter, &mut terms);
    let fixed = terms
        .iter()
        .filter_map(|term| {
            if let Kind::Binary(op, a, b) = &term.kind
                && op == "="
                && let Kind::Column(slot) = a.kind
                && matches!(a.ty, Type::Int2 | Type::Int4 | Type::Int8)
                && matches!(b.kind, Kind::Literal(Value::Integer(_)))
                && matches!(b.ty, Type::Int2 | Type::Int4 | Type::Int8)
            {
                Some(slot)
            } else {
                None
            }
        })
        .collect::<BTreeSet<_>>();
    !fixed.is_empty()
        && query.projections.iter().all(|expr| match expr.kind {
            Kind::Literal(_) => true,
            Kind::Column(slot) => fixed.contains(&slot),
            _ => false,
        })
}

fn interval_key(text: &str) -> Scalar<'static> {
    Scalar::Interval(crate::sql::clock_types::comparison_micros(text).expect("validated interval"))
}

fn scalar(value: &Value) -> Scalar<'_> {
    match value {
        Value::Integer(n) => Scalar::Integer(*n),
        Value::Scalar(crate::sql::discovery::Kind::Bpchar, s) => {
            Scalar::Bpchar(s.trim_end_matches(' '))
        }
        Value::Scalar(crate::sql::discovery::Kind::Interval, text) => interval_key(text),
        Value::Enum(e) => Scalar::Enum(e),
        Value::Range(v) => Scalar::Range(v),
        Value::MultiRange(v) => Scalar::MultiRange(v),
        Value::Uuid(v) => Scalar::Uuid(v),
        Value::Inet(ip) => Scalar::Inet(*ip),
        Value::Null => Scalar::Null,
        _ => unreachable!("validated index key"),
    }
}

fn range<'a>(expr: &'a Bound, index: &Index<'_>) -> Option<(Endpoint<'a>, Endpoint<'a>)> {
    let Kind::Binary(op, a, b) = &expr.kind else {
        return None;
    };
    // Removing the bpchar width preserves its blank-insensitive ordering.
    let key = match &a.kind {
        Kind::Cast(inner, _)
            if matches!(inner.ty, Type::Character(_))
                && a.ty == Type::Scalar(crate::sql::discovery::Kind::Bpchar) =>
        {
            &inner.kind
        }
        other => other,
    };
    let (Kind::Column(slot), Kind::Literal(value)) = (key, &b.kind) else {
        return None;
    };
    if *slot != index.column {
        return None;
    }
    if let Access::Hash(hash) = index.access {
        if op != "=" || !hash.usable(value) {
            return None;
        }
        return Some(((Scalar::Hash(value), false), (Scalar::Hash(value), true)));
    }
    if !matches!(
        value,
        Value::Integer(_)
            | Value::Enum(_)
            | Value::Uuid(_)
            | Value::Range(_)
            | Value::MultiRange(_)
            | Value::Scalar(
                crate::sql::discovery::Kind::Interval | crate::sql::discovery::Kind::Bpchar,
                _
            )
    ) {
        return None;
    }
    let n = scalar(value);
    let min = (Scalar::Min, false);
    let max = (Scalar::Null, false);
    Some(match op.as_str() {
        "=" => ((n, false), (n, true)),
        ">" => ((n, true), max),
        ">=" => ((n, false), max),
        "<" => (min, (n, false)),
        "<=" => (min, (n, true)),
        _ => return None,
    })
}

fn indexes(table: &Table) -> impl Iterator<Item = Index<'_>> {
    let primary = table.primary_key.iter().filter_map(|pk| {
        let &[column] = pk.columns.as_slice() else {
            return None;
        };
        (!pk.deferred).then_some(Index {
            name: &pk.name,
            column,
            access: Access::Primary,
        })
    });
    let ordinary = table.ordered_indexes.iter().filter_map(|index| {
        if index.predicate.is_some() || index.expressions.is_some() || index.order.is_some() {
            return None;
        }
        Some(Index {
            name: &index.name,
            column: index.columns[0],
            access: Access::Ordinary(index),
        })
    });
    let unique = table.unique_indexes.iter().filter_map(|idx| {
        let &[column] = idx.columns.as_slice() else {
            return None;
        };
        (matches!(
            table.columns[column].ty,
            Type::Enum(_) | Type::Character(_) | Type::Int2 | Type::Int4 | Type::Int8
        ) && idx.order.is_none()
            && !idx.invalid
            && idx.predicate.is_none()
            && idx.attributes() == [column + 1])
        .then_some(Index {
            name: &idx.name,
            column,
            access: Access::Unique,
        })
    });
    let hashes = table.gin_indexes.iter().filter_map(|idx| {
        idx.hash.then_some(Index {
            name: &idx.name,
            column: idx.column,
            access: Access::Hash(idx),
        })
    });
    primary
        .chain(ordinary)
        .filter(|index| {
            matches!(
                table.columns[index.column].ty,
                Type::Int2 | Type::Int4 | Type::Int8
            ) || (matches!(index.access, Access::Ordinary(_))
                && (matches!(
                    table.columns[index.column].ty,
                    Type::Uuid | Type::Inet | crate::sql::clock_types::INTERVAL
                ) || crate::sql::ranges::btree(table.columns[index.column].ty)))
        })
        .chain(unique)
        .chain(hashes)
}

fn partial_indexes<'a>(
    table: &'a Table,
) -> impl Iterator<Item = (Index<'a>, index_predicate::Predicate)> {
    table.ordered_indexes.iter().filter_map(move |index| {
        let &[column] = index.columns.as_ref() else {
            return None;
        };
        if index.expressions.is_some()
            || index.order.is_some()
            || !matches!(
                table.columns[column].ty,
                Type::Int2 | Type::Int4 | Type::Int8
            )
        {
            return None;
        }
        let sql = index.predicate.as_deref()?;
        let predicate = index_predicate::Predicate::compile(Some(sql), &table.columns).ok()?;
        Some((
            Index {
                name: &index.name,
                column,
                access: Access::Ordinary(index),
            },
            predicate,
        ))
    })
}

// PostgreSQL adds equality-class restrictions after ordinary restrictions.
// Only reorder simple comparisons where evaluation cannot fail.
fn order_equalities(terms: &mut [&Bound]) {
    if terms.iter().all(|term| {
        let Kind::Binary(op, left, right) = &term.kind else {
            return false;
        };
        matches!(op.as_str(), "=" | ">" | "<" | ">=" | "<=" | "<>" | "!=")
            && matches!(left.kind, Kind::Column(_))
            && matches!(
                (left.ty, right.ty, &right.kind),
                (
                    Type::Int2 | Type::Int4 | Type::Int8,
                    Type::Int2 | Type::Int4 | Type::Int8,
                    Kind::Literal(Value::Integer(_))
                ) | (Type::Name, Type::Name, Kind::Literal(Value::Text(_)))
            )
    }) {
        terms.sort_by_key(|term| matches!(&term.kind, Kind::Binary(op,_,_) if op=="="));
    }
}

impl Catalog {
    pub(crate) fn explain_nextval(
        &self,
        input: Select,
        slot: usize,
        sequence: &str,
        context: EvaluationContext,
    ) -> Result<Output> {
        use explain::{detail, node, unsupported};
        let query = prepare_select_with_parameters_with_context(input, self, &[], context.into())?;
        let plan = Plan::build(&query, context.scans).ok_or_else(unsupported)?;
        if plan.bitmap || plan.covering || plan.ordered_key.is_some() {
            return Err(unsupported());
        }
        let [(key, descending)] = query.order.as_slice() else {
            return Err(unsupported());
        };
        let sort = match key {
            Key::Output(i) => &query.projections[*i],
            Key::Expression(e) => e,
        };
        let Kind::Column(sort) = sort.kind else {
            return Err(unsupported());
        };
        let column = |i: usize| quote(&plan.table.columns[i].name);
        let mut input = Vec::new();
        let mut outputs = Vec::new();
        let mut wrapped = Vec::new();
        for (i, expr) in query.projections.iter().enumerate() {
            if i == slot {
                let next = format!(
                    "nextval('{}'::regclass)",
                    quote(sequence).replace(char::from(39), "''")
                );
                wrapped.push(format!("({next})"));
                outputs.push(next);
            } else {
                let Kind::Column(col) = expr.kind else {
                    return Err(unsupported());
                };
                let name = column(col);
                if !input.contains(&name) {
                    input.push(name.clone());
                }
                outputs.push(name.clone());
                wrapped.push(name);
            }
        }
        let key = column(sort);
        if !input.contains(&key) {
            input.push(key.clone());
            outputs.push(key.clone());
            wrapped.push(key.clone());
        }
        let table = quote(plan.name);
        let mut lines = Vec::new();
        node(&mut lines, 0, "Limit");
        detail(&mut lines, 0, "Output", &wrapped.join(", "));
        let direction = if *descending { " DESC" } else { "" };
        if let Some(index) = plan.index {
            let backward = if *descending { " Backward" } else { "" };
            node(
                &mut lines,
                1,
                &format!(
                    "Index Scan{backward} using {} on public.{table}",
                    quote(index.name)
                ),
            );
            detail(&mut lines, 1, "Output", &outputs.join(", "));
        } else {
            node(&mut lines, 1, "Result");
            detail(&mut lines, 1, "Output", &outputs.join(", "));
            node(&mut lines, 2, "Sort");
            detail(&mut lines, 2, "Output", &input.join(", "));
            detail(
                &mut lines,
                2,
                "Sort Key",
                &format!("{table}.{key}{direction}"),
            );
            node(&mut lines, 3, &format!("Seq Scan on public.{table}"));
            detail(&mut lines, 3, "Output", &input.join(", "));
        }
        Ok(explain::output(lines))
    }
}

fn spatial_key(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Parameter(_) | Kind::Literal(_) => true,
        Kind::Cast(a, _) => spatial_key(a),
        Kind::Geometry(crate::sql::functions::Function::Point, a, b) => {
            spatial_key(a) && spatial_key(b)
        }
        Kind::Binary(op, a, b) if op == "box" || op == "single_box" => {
            spatial_key(a) && spatial_key(b)
        }
        _ => false,
    }
}

fn simple(expr: &Bound) -> bool {
    if let Some((_, a, b)) = gist::range::condition(expr) {
        return (matches!(a.kind, Kind::Column(_)) || gist::range::expression(a).is_some())
            && gist::range::key(b);
    }
    match &expr.kind {
        Kind::Literal(_) | Kind::Column(_) | Kind::Parameter(_) => true,
        Kind::RangeCall(
            crate::sql::ranges::calls::Op::Lower | crate::sql::ranges::calls::Op::Upper,
            args,
        )
        | Kind::Identifier(crate::sql::functions::Function::Repeat, args, _) => {
            args.iter().all(simple)
        }
        Kind::Cast(input, _) if expr.ty == Type::Numeric && input.ty == Type::Text => simple(input),
        Kind::GeometryProperty(
            crate::sql::geometry::Property::Circle(
                crate::sql::functions::Function::CircleArea
                | crate::sql::functions::Function::CircleCenter
                | crate::sql::functions::Function::Radius,
            )
            | crate::sql::geometry::Property::Center,
            arg,
        ) => simple(arg),
        Kind::Binary(op, a, b)
            if op == "circle"
                || op == "[]"
                    && matches!(
                        a.ty,
                        crate::sql::geometry::spatial::POINT | crate::sql::geometry::spatial::BOX
                    ) =>
        {
            simple(a) && simple(b)
        }
        Kind::Is(arg, _, _) | Kind::Not(arg) => simple(arg),
        Kind::FloatMath(crate::sql::float_math::Op::Round, args) => args.iter().all(simple),
        Kind::Similar(args) if expr.ty == Type::Bool => args.iter().all(simple),
        // Zone conversion can be evaluated as a row filter. Only a bare
        // column comparison qualifies as an ordinary index bound below.
        Kind::Zone(
            crate::sql::zone_call::Operation::AtTimestamp
            | crate::sql::zone_call::Operation::Timestamp,
            args,
        ) => args.iter().all(simple),
        Kind::RowCompare(_, pairs) => pairs.iter().all(simple),
        Kind::In(list) => ordered::membership(list),
        Kind::ScalarArray(plan) => ordered::integer_array(plan),
        Kind::Cast(arg, _)
            if ([expr.ty, arg.ty].into_iter().all(|ty| {
                ty.is_numeric() || matches!(ty, Type::Int2 | Type::Int4 | Type::Int8)
            })) || (expr.ty.base_type()
                == Type::Scalar(crate::sql::discovery::Kind::Bpchar)
                && (arg.ty.base_type() == expr.ty.base_type()
                    || arg.ty.string_cast_type() == Type::Text)) =>
        {
            simple(arg)
        }
        Kind::Cast(arg, _)
            if expr.ty == Type::Text && arg.ty.domain_base().string_cast_type() == Type::Text =>
        {
            simple(arg)
        }
        Kind::Binary(op, a, b)
            if matches!(
                op.as_str(),
                "<->"
                    | "~~"
                    | "~~*"
                    | "~"
                    | "~="
                    | "^@"
                    | "starts_with"
                    | "~<~"
                    | "~>~"
                    | "~<=~"
                    | "~>=~"
                    | "<@"
                    | "@>"
                    | "&&"
                    | "<<="
                    | ">>="
                    | "<<"
                    | ">>"
                    | "<<|"
                    | "|>>"
                    | "&<|"
                    | "|&>"
                    | "&<"
                    | "&>"
                    | "and"
                    | "or"
                    | "="
                    | "<"
                    | ">"
                    | "<="
                    | ">="
                    | "<>"
                    | "!="
            ) =>
        {
            simple(a) && simple(b)
        }
        _ => spatial_key(expr),
    }
}

impl<'a> Plan<'a> {
    pub(super) fn build(
        query: &'a PreparedSelect<'_>,
        scans: crate::sql::settings::ScanSettings,
    ) -> Option<Self> {
        Self::build_scan(query, scans, false)
    }

    pub(super) fn locking(
        query: &'a PreparedSelect<'_>,
        mut scans: crate::sql::settings::ScanSettings,
    ) -> Option<Self> {
        scans.indexonlyscan = false;
        let plan = Self::build_scan(query, scans, true)?;
        (!plan.covering
            && plan.composite.is_none()
            && plan.spatial.is_none()
            && plan.range.is_none()
            && plan.circle.is_none())
        .then_some(plan)
    }

    fn build_scan(
        query: &'a PreparedSelect<'_>,
        scans: crate::sql::settings::ScanSettings,
        locking: bool,
    ) -> Option<Self> {
        let [
            SourcePlan {
                kind: SourceKind::Table(table, name),
                ..
            },
        ] = query.plans.as_slice()
        else {
            return None;
        };
        let count_rows =
            matches!(query.aggregates.as_slice(),[a] if a.counts_rows()) && query.order.is_empty();
        let ordered_unique = ordered::ordered_distinct(query);
        let mut terms = Vec::new();
        if let Some(filter) = &query.filter {
            clauses(filter, &mut terms);
            if query.distinct {
                order_equalities(&mut terms);
            }
        }
        let disjunction = if query.order.is_empty()
            && query.window.is_none()
            && !count_rows
            && scans.indexscan
            && !query.distinct
            && !locking
        {
            disjunction::Scan::build(table, &terms, query)
        } else {
            None
        };
        let correlated_integer = (!locking && scans.indexscan && scans.indexonlyscan)
            .then(|| correlated_integer::Scan::build(query, count_rows))
            .flatten();
        if query.union.is_some()
            || (query.distinct && !ordered_unique && !single_value(query))
            || disjunction.is_none()
                && correlated_integer.is_none()
                && !query.memberships.is_empty()
            || (!query.aggregates.is_empty() && !count_rows)
            || !query.group_by.is_empty()
            || query.having.is_some()
            || !query
                .projections
                .iter()
                .all(|p| simple(p) || query.window.is_some() && matches!(p.kind, Kind::RowNumber))
            || disjunction.is_none()
                && correlated_integer.is_none()
                && query.filter.as_ref().is_some_and(|f| !simple(f))
            || query
                .order
                .iter()
                .any(|(key, _)| matches!(key, Key::Expression(e) if !simple(e)))
        {
            return None;
        }
        let order = match query.order.as_slice() {
            [(key, descending)] => {
                let expr = match key {
                    Key::Expression(expr) => expr,
                    Key::Output(slot) => &query.projections[*slot],
                };
                if let Kind::Column(slot) = expr.kind {
                    Some((slot, *descending))
                } else {
                    None
                }
            }
            _ => None,
        };
        let mut plan = Self {
            table,
            name,
            index: None,
            network: None,
            direction: None,
            covering: false,
            locking,
            bitmap: false,
            count_rows,
            distinct_limit: query.distinct && !ordered_unique,
            ordered_unique,
            dependent_exists: query.projections.is_empty() && !query.outer_parameters.is_empty(),
            circle: None,
            spatial: None,
            dependent: None,
            correlated_integer,
            regex: None,
            range: None,
            window: query.window.is_some(),
            spatial_order: None,
            brin: None,
            grouped_or: None,
            pair: None,
            disjunction,
            nested_bitmap: None,
            composite: None,
            boolean: None,
            ordered_key: None,
            disabled: !scans.seqscan,
            bounds: ((Scalar::Min, false), (Scalar::Null, true)),
            conditions: Vec::new(),
            filters: terms,
            rechecks: Vec::new(),
        };
        if plan.correlated_integer.is_some() || plan.disjunction.is_some() {
            plan.disabled = false;
            return Some(plan);
        }
        if scans.indexscan
            && let Some(target) = dependent::Target::build(table, query)
        {
            plan.dependent = Some(target);
            plan.disabled = false;
            return Some(plan);
        }
        if count_rows && scans.bitmapscan && plan.mixed_pattern() {
            return Some(plan);
        }
        if scans.indexscan
            && !locking
            && let Some(scan) = boolean::Scan::build(query, table)
        {
            plan.direction = Some(scan.backward);
            plan.boolean = Some(scan);
            plan.disabled = false;
            return Some(plan);
        }
        if scans.indexscan && scans.indexonlyscan && plan.use_ordered_key(query) {
            return Some(plan);
        }
        if ordered_unique {
            return None;
        }
        if query.order.is_empty() && query.window.is_none() && !count_rows {
            plan.composite =
                covering::Scan::resolve(table, &plan.filters, scans, query.count.is_some());
            if plan.composite.is_some() {
                return Some(plan);
            }
        }
        // Avoid index setup on small analyzed relations. With no statistics,
        // prefer equality probes, then bounded ranges or ordered access.
        if (scans.seqscan && table.estimated_rows.is_some_and(|rows| rows < 128))
            || (!scans.indexscan && !scans.bitmapscan)
        {
            return Some(plan);
        }
        if query.window.is_none()
            && let [term] = plan.filters.as_slice()
        {
            let bitmap = scans.bitmapscan && (!scans.indexscan || query.order.is_empty());
            if let Some(probe) = regex::Probe::like(table, term, bitmap) {
                plan.bitmap = bitmap;
                plan.disabled = false;
                if !bitmap {
                    plan.direction = order
                        .filter(|&(i, desc)| i == probe.column() && !desc)
                        .map(|_| false);
                    plan.covering = scans.indexonlyscan
                        && query
                            .projections
                            .iter()
                            .all(|p| matches!(p.kind,Kind::Column(i) if i==probe.column()));
                }
                plan.regex = Some(probe);
                return Some(plan);
            }
        }
        if scans.indexscan
            && scans.indexonlyscan
            && query.window.is_none()
            && let Some(scan) = gist::expression::Scan::resolve(table, query, count_rows)
        {
            if let [(Key::Expression(e), false)] = query.order.as_slice() {
                plan.spatial_order = Some(e);
            }
            plan.circle = Some(scan);
            plan.covering = true;
            plan.disabled = false;
            plan.conditions = std::mem::take(&mut plan.filters);
            return Some(plan);
        }
        if scans.indexscan && query.window.is_none() {
            if let [term] = plan.filters.as_slice() {
                if let Some(probe) = regex::Probe::build(table, term) {
                    plan.regex = Some(probe);
                    plan.disabled = false;
                    return Some(plan);
                }
            }
        }
        if count_rows
            && !scans.seqscan
            && (scans.indexscan || scans.bitmapscan)
            && plan.filters.is_empty()
            && let Some(probe) = gist::Probe::all_points(table)
        {
            plan.bitmap = !scans.indexscan;
            plan.covering = !plan.bitmap && scans.indexonlyscan;
            plan.spatial = Some(probe);
            plan.disabled = false;
            return Some(plan);
        }
        if scans.indexscan && plan.filters.len() <= 1 {
            if !query.outer_parameters.is_empty()
                && let Some(path) = lateral_spatial::path(query)
            {
                plan.spatial_order = Some(path.key);
                plan.covering = scans.indexonlyscan && path.covering;
                plan.disabled = false;
                return Some(plan);
            }
            if let Some(key) = query
                .window
                .as_ref()
                .filter(|_| query.order.is_empty())
                .and_then(|w| w.spatial_key(&query.projections))
                .or(match query.order.as_slice() {
                    [(Key::Expression(e), false)] if matches!(e.ty, Type::Float8) => Some(e),
                    _ => None,
                })
            {
                if let Some(probe) = gist::Probe::ordered(table, plan.filters.first().copied(), key)
                {
                    plan.covering =
                        scans.indexonlyscan && probe.can_cover(table, query, count_rows);
                    plan.spatial = Some(probe);
                    plan.spatial_order = Some(key);
                    plan.disabled = false;
                    plan.conditions = std::mem::take(&mut plan.filters);
                    return Some(plan);
                }
            }
        }
        if scans.indexscan
            && plan.filters.len() > 1
            && table
                .gist_indexes
                .iter()
                .any(|idx| !idx.additional.is_empty())
        {
            for (i, term) in plan.filters.iter().enumerate() {
                if let Some(probe) = gist::Probe::resolve(table, term) {
                    plan.conditions.push(plan.filters.remove(i));
                    plan.spatial = Some(probe);
                    plan.disabled = false;
                    return Some(plan);
                }
            }
        }
        if scans.indexscan || scans.bitmapscan {
            if let [term] = plan.filters.as_slice() {
                if let Some(scan) = gist::range::Scan::resolve(
                    table,
                    term,
                    scans.indexscan && scans.indexonlyscan,
                    query,
                ) {
                    plan.range = Some(scan);
                    plan.disabled = false;
                    plan.bitmap = !scans.indexscan;
                    plan.conditions = std::mem::take(&mut plan.filters);
                    return Some(plan);
                }
                if let Some(probe) = gist::Probe::resolve(table, term) {
                    if scans.seqscan && probe.single_region_leaf(table) {
                        return Some(plan);
                    }
                    if !scans.indexscan && !probe.partitioned() && !probe.point_bitmap(table) {
                        return Some(plan);
                    }
                    if let Some(column) = probe.network_column() {
                        if !scans.indexscan {
                            return Some(plan);
                        }
                        plan.covering = scans.indexonlyscan
                            && !plan.count_rows
                            && (query.order.is_empty() || order.is_some_and(|(i, _)| i == column))
                            && query
                                .projections
                                .iter()
                                .all(|expr| matches!(expr.kind,Kind::Column(n) if n==column));
                    }
                    plan.bitmap = !scans.indexscan || scans.bitmapscan && probe.is_text();
                    plan.covering |= !plan.bitmap
                        && scans.indexonlyscan
                        && (probe.can_cover(table, query, count_rows)
                            || count_rows && probe.is_text());
                    plan.spatial = Some(probe);
                    plan.disabled = false;
                    if !matches!(&term.kind,Kind::Binary(op,..) if op=="starts_with") {
                        plan.conditions = std::mem::take(&mut plan.filters);
                    }
                    return Some(plan);
                }
            }
        }
        if scans.bitmapscan
            && let Some(filter) = &query.filter
            && let Some(pair) = bitmap::Pair::partial(table, filter).or_else(|| {
                bitmap::Pair::joint(table, name, query.lookup_catalog?, filter, &plan.filters)
            })
        {
            plan.pair = Some(pair);
            plan.disabled = false;
            return Some(plan);
        }
        if scans.bitmapscan
            && !locking
            && let Some(scan) = grouped_or::Scan::build(table, &plan.filters)
        {
            plan.grouped_or = Some(scan);
            plan.disabled = false;
            return Some(plan);
        }
        if scans.bitmapscan
            && count_rows
            && let Some(tree) = query
                .filter
                .as_ref()
                .and_then(|term| bitmap::tree::Tree::build(table, term, scans.work_mem_kb as usize))
        {
            plan.nested_bitmap = Some(tree);
            plan.disabled = false;
            return Some(plan);
        }
        if scans.bitmapscan {
            if let Some(pair) = query
                .filter
                .as_ref()
                .and_then(|filter| bitmap::Pair::build(table, filter))
                .filter(|pair| {
                    !scans.indexscan
                        || pair.hash_union()
                        || pair.selective_union(table)
                        || (count_rows && pair.array_intersection())
                })
            {
                plan.pair = Some(pair);
                plan.disabled = false;
                return Some(plan);
            }
        }
        if scans.indexscan {
            if let [term] = plan.filters.as_slice() {
                if let Kind::Binary(op, a, b) = &term.kind {
                    let (key, value) = if matches!(op.as_str(), ">>" | ">>=") {
                        (b, a)
                    } else {
                        (a, b)
                    };
                    if let (Kind::Column(slot), Kind::Literal(Value::Inet(ip))) =
                        (&key.kind, &value.kind)
                    {
                        if matches!(op.as_str(), "<<" | "<<=" | ">>" | ">>=") {
                            if let Some(idx) = indexes(table).find(|idx| {
                                idx.column == *slot && matches!(idx.access, Access::Ordinary(_))
                            }) {
                                let strict = op.len() == 2;
                                plan.network = Some((*slot, strict, *ip));
                                plan.bounds = (
                                    (Scalar::Inet(ip.network()), strict),
                                    (Scalar::Inet(ip.broadcast().host()), true),
                                );
                                plan.index = Some(idx);
                                plan.disabled = false;
                                plan.direction = order.filter(|(i, _)| i == slot).map(|(_, d)| d);
                                return Some(plan);
                            }
                        }
                    }
                }
            }
        }
        if scans.bitmapscan {
            if (!scans.seqscan || table.rows.len() >= 1000)
                && let Some(idx) = table
                    .gin_indexes
                    .iter()
                    .find(|idx| plan.filters.iter().any(|term| idx.supports_array(term)))
            {
                plan.index = Some(Index {
                    name: &idx.name,
                    column: idx.column,
                    access: Access::Gin(idx),
                });
                (plan.conditions, plan.filters) = plan
                    .filters
                    .into_iter()
                    .partition(|term| idx.supports_array(term));
                plan.bitmap = true;
                plan.disabled = false;
                return Some(plan);
            }
            for (i, term) in plan.filters.iter().enumerate() {
                let Kind::Binary(op, a, b) = &term.kind else {
                    continue;
                };
                if !matches!(op.as_str(), "<" | "<=" | "=" | ">=" | ">") {
                    continue;
                }
                let mut key = a.as_ref();
                while let Kind::Cast(inner, _) = &key.kind {
                    key = inner;
                }
                let Kind::Column(column) = key.kind else {
                    continue;
                };
                let mut literal = b.as_ref();
                while let Kind::Cast(inner, _) = &literal.kind {
                    literal = inner;
                }
                if !matches!(literal.kind, Kind::Literal(_)) {
                    continue;
                }
                if let Some(idx) = table
                    .gin_indexes
                    .iter()
                    .find(|idx| idx.class.is_some() && idx.column == column)
                {
                    plan.index = Some(Index {
                        name: &idx.name,
                        column,
                        access: Access::Gin(idx),
                    });
                    // Equality on an unmodified column makes that ORDER BY key constant.
                    // Boolean predicates are simplified separately by the planner.
                    if op == "="
                        && a.ty != Type::Bool
                        && a.ty == b.ty
                        && (matches!(a.kind, Kind::Column(_))
                            || (matches!(key.ty, Type::Character(_))
                                && a.ty == Type::Scalar(crate::sql::discovery::Kind::Bpchar)))
                    {
                        plan.direction = order.filter(|(i, _)| *i == column).map(|(_, desc)| desc);
                    }
                    plan.conditions.push(plan.filters.remove(i));
                    plan.bitmap = true;
                    plan.disabled = false;
                    return Some(plan);
                }
            }
        }
        let mut best = 0;
        for index in
            indexes(table).chain(partial_indexes(table).filter_map(|(index, guard)| {
                guard.implied_by(query.filter.as_ref()).then_some(index)
            }))
        {
            if matches!(index.access, Access::Unique)
                && matches!(
                    table.columns[index.column].ty,
                    Type::Int2 | Type::Int4 | Type::Int8
                )
                && (!scans.indexscan || !order.is_some_and(|(slot, _)| slot == index.column))
            {
                continue;
            }
            let mut score = 0;
            for term in &plan.filters {
                if let Some((lo, hi)) = range(term, &index) {
                    score = score.max(if lo.0 == hi.0 { 4 } else { 2 });
                }
            }
            if scans.indexscan
                && !matches!(index.access, Access::Hash(_))
                && order.is_some_and(|(slot, _)| slot == index.column)
            {
                score += 1;
            }
            if score > best {
                best = score;
                plan.index = Some(index);
            }
        }
        if plan.index.is_none() && scans.bitmapscan {
            if let [term] = plan.filters.as_slice() {
                if let Some(probe) = brin::Probe::resolve(table, term, scans.seqscan) {
                    plan.brin = Some(probe);
                    plan.bitmap = true;
                    plan.disabled = false;
                    plan.conditions = std::mem::take(&mut plan.filters);
                }
            }
        }
        if let Some(index) = &plan.index {
            // Use the integer directory to cost equality scans without fetching any rows.
            if count_rows
                && scans.seqscan
                && table.estimated_rows.is_some()
                && let [term] = plan.filters.as_slice()
                && let Access::Ordinary(def) = index.access
                && let Some(((Scalar::Integer(n), false), (Scalar::Integer(end), true))) =
                    range(term, index)
                && n == end
                && let Some(hits) = def.integer_hits(n)
                && hits * 3 + table.rows.len().max(1).ilog2() as usize >= table.rows.len()
            {
                plan.index = None;
                return Some(plan);
            }
            let unordered_range = order.is_none()
                && matches!(index.access, Access::Ordinary(_))
                && crate::sql::ranges::btree(table.columns[index.column].ty);
            // Inequalities without statistics can touch much of the heap.
            // Avoid a random heap fetch for every match on small relations.
            if unordered_range && scans.seqscan && table.rows.len() < 128 && best == 2 {
                plan.index = None;
                return Some(plan);
            }
            plan.disabled = false;
            let residual_or = order.is_none()
                && best == 4
                && matches!(index.access,Access::Ordinary(def) if def.columns.len()>1)
                && plan
                    .filters
                    .iter()
                    .any(|term| matches!(&term.kind,Kind::Binary(op,_,_) if op=="or"));
            plan.bitmap = !scans.indexscan || (unordered_range || residual_or) && scans.bitmapscan;
            plan.direction = order
                .filter(|_| !plan.bitmap && !matches!(index.access, Access::Hash(_)))
                .filter(|(slot, _)| *slot == index.column)
                .map(|(_, desc)| desc);
            plan.filters.retain(|term| {
                if matches!(index.access, Access::Hash(_)) && !plan.conditions.is_empty() {
                    return true;
                }
                if let Some((lower, upper)) = range(term, index) {
                    plan.bounds.0 = plan.bounds.0.max(lower);
                    plan.bounds.1 = plan.bounds.1.min(upper);
                    plan.conditions.push(term);
                    false
                } else {
                    true
                }
            });
            if !locking
                && let Access::Ordinary(def) = index.access
                && let Some(sql) = def.predicate.as_deref()
                && let Ok(predicate) =
                    index_predicate::Predicate::compile(Some(sql), &table.columns)
            {
                plan.filters.retain(|term| {
                    if !predicate.guarantees(term) {
                        return true;
                    }
                    if plan.bitmap {
                        plan.rechecks.push(term);
                    }
                    false
                });
            }
            // A count must consume every candidate. When a hash bucket has
            // multiple hits, group heap visits and preserve collision checks.
            if count_rows
                && scans.bitmapscan
                && let Access::Hash(hash) = index.access
                && let Scalar::Hash(value) = plan.bounds.0.0
                && hash.matches(value).nth(1).is_some()
            {
                plan.bitmap = true;
            }
            plan.covering = !plan.bitmap
                && scans.indexonlyscan
                && (matches!(index.access, Access::Primary)
                    || matches!(index.access, Access::Ordinary(def) if def.intervals().is_some() || def.predicate.is_some() && def.groups().is_some()))
                && plan.filters.is_empty()
                && (query.order.is_empty() || plan.direction.is_some())
                && query
                    .projections
                    .iter()
                    .all(|expr| matches!(expr.kind,Kind::Column(col) if col==index.column));
            if count_rows
                && !plan.bitmap
                && scans.indexonlyscan
                && plan.filters.is_empty()
                && matches!(index.access,Access::Ordinary(def) if def.groups().is_some())
            {
                plan.covering = true;
            }
        } else if !plan.bitmap {
            order_equalities(&mut plan.filters);
        }
        Some(plan)
    }

    pub(super) fn ordered_unique(&self) -> bool {
        self.ordered_unique
    }
    pub(super) fn ordered(&self) -> bool {
        self.direction.is_some() || self.spatial_order.is_some() || self.dependent.is_some()
    }

    pub(super) fn scan(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        let rows = &self.table.rows;
        if rows.len()
            > if self.count_rows
                || self.window
                || self.dependent_exists
                || self.spatial.is_some()
                || self.spatial_order.is_some()
                || self.circle.is_some()
                || self.dependent.is_some()
                || self.disjunction.is_some()
            {
                MAX_TABLE_ROWS
            } else {
                MAX_ROWS
            }
        {
            return Err(limit("cross join row limit exceeded"));
        }
        if rows.bytes() > MAX_BYTES {
            return Err(limit("cross join memory limit exceeded"));
        }
        if self.count_rows {
            let mut count = 0;
            self.scan_input(parameters, context, &mut |_| {
                count += 1;
                Ok(true)
            })?;
            let mut result = vec![Value::Null; self.table.columns.len()];
            result.push(Value::Integer(count));
            visit(&result)?;
            return Ok(());
        }
        if self.distinct_limit {
            return self.scan_input(parameters, context, &mut |row| {
                visit(row)?;
                Ok(false)
            });
        }
        self.scan_input(parameters, context, visit)
    }

    // Construct a search box once per rescan using the current outer row.
    fn rescan_key(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Option<Bound>> {
        if self.index.is_some()
            || self.table.gist_indexes.is_empty()
            || !(context.scans.indexscan || context.scans.bitmapscan)
        {
            return Ok(None);
        }
        let [term] = self.filters.as_slice() else {
            return Ok(None);
        };
        let Kind::Binary(_, a, b) = &term.kind else {
            return Ok(None);
        };
        if !matches!(a.kind, Kind::Column(_))
            || !matches!(
                b.kind,
                Kind::Binary(..) | Kind::Geometry(..) | Kind::Parameter(_)
            )
            || !spatial_key(b)
        {
            return Ok(None);
        }
        let mut condition = (*term).clone();
        if let Kind::Binary(_, _, key) = &mut condition.kind {
            key.kind = Kind::Literal(bind::evaluate(b, &[], parameters, context)?);
        }
        Ok(Some(condition))
    }

    pub(super) fn scan_input(
        &self,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
    ) -> Result<()> {
        if self.empty() {
            return Ok(());
        }
        if let Some(scan) = &self.boolean {
            return scan.scan(self.table, context, visit);
        }
        if let Some(scan) = &self.correlated_integer {
            return scan.scan(self.table, parameters, context, visit);
        }
        let rows = &self.table.rows;
        if let Some(scan) = &self.disjunction {
            return scan.scan(rows, parameters, context, visit);
        }
        if let Some(scan) = &self.grouped_or {
            return scan.scan(self.table, parameters, context, visit);
        }
        if let Some(tree) = &self.nested_bitmap {
            return tree.scan(self.table, context, visit);
        }
        if let Some(pair) = &self.pair {
            return pair.scan(rows, context, parameters, self.count_rows, visit);
        }
        let recheck = self.ordered_key.is_some()
            || self.circle.is_some()
            || self.spatial.is_some()
            || self.range.is_some()
            || self.bitmap
            || self
                .index
                .as_ref()
                .is_some_and(|idx| matches!(idx.access, Access::Hash(_)));
        let mut emit = |row: &[Value]| {
            context.check_timeout()?;
            for filter in self
                .conditions
                .iter()
                .filter(|_| recheck)
                .chain(&self.rechecks)
                .chain(&self.filters)
            {
                if bind::evaluate(filter, row, parameters, context)? != Value::Bool(true) {
                    return Ok(true);
                }
            }
            visit(row)
        };
        if let Some(target) = &self.dependent {
            return target.scan(self.table, parameters, context, &mut emit);
        }
        if let Some(key) = self.ordered_key {
            if self.covering
                && key.columns.iter().all(|&i| {
                    matches!(
                        self.table.columns[i].ty,
                        Type::Int2 | Type::Int4 | Type::Int8
                    )
                })
                && !self
                    .conditions
                    .iter()
                    .any(|expr| matches!(expr.kind, Kind::In(_)))
            {
                let entries = rows.integer_keys(key);
                let mut row = vec![Value::Null; self.table.columns.len()];
                if let &[column] = key.columns.as_ref() {
                    return self.walk(
                        &entries,
                        |value| value.map_or(Scalar::Null, Scalar::Integer),
                        |value| {
                            row[column] = value.map_or(Value::Null, Value::Integer);
                            emit(&row)
                        },
                    );
                }
                let width = key.columns.len();
                let boundary = |bound| {
                    let mut lo = 0;
                    let mut hi = entries.len() / width;
                    while lo < hi {
                        let mid = (lo + hi) / 2;
                        if (
                            entries[mid * width].map_or(Scalar::Null, Scalar::Integer),
                            false,
                        ) < bound
                        {
                            lo = mid + 1;
                        } else {
                            hi = mid;
                        }
                    }
                    lo * width
                };
                let start = boundary(self.bounds.0);
                let end = boundary(self.bounds.1);
                let mut chunks = entries[start..end.max(start)].chunks_exact(width);
                while let Some(values) = if self.direction == Some(true) {
                    chunks.next_back()
                } else {
                    chunks.next()
                } {
                    for (&slot, &value) in key.columns.iter().zip(values) {
                        row[slot] = value.map_or(Value::Null, Value::Integer);
                    }
                    if !emit(&row)? {
                        break;
                    }
                }
                return Ok(());
            }
            let mut positions = ordered::ranges(self.table, key, &self.conditions)
                .into_iter()
                .flatten();
            while let Some(&pos) = if self.direction == Some(true) {
                positions.next_back()
            } else {
                positions.next()
            } {
                if !emit(&rows[pos])? {
                    break;
                }
            }
            return Ok(());
        }
        if let Some(scan) = &self.circle {
            return scan.scan(self.table, &mut emit);
        }
        if let Some(probe) = &self.brin {
            return probe.scan(self.table, context, &mut emit);
        }
        if let Some(probe) = &self.regex {
            return probe.scan(self.table, self.bitmap, &mut emit);
        }
        if let Some(scan) = &self.composite {
            return scan.run(self.table, context, &mut emit);
        }
        if let Some(scan) = &self.range {
            return scan.scan(self.table, parameters, context, self.bitmap, &mut emit);
        }
        if let Some(probe) = &self.spatial {
            if self.covering && probe.is_text() {
                return probe.text_only(self.table, &mut emit);
            }
            if probe.partitioned_point(self.table) {
                return probe.point_scan(self.table, self.bitmap, self.covering, &mut emit);
            }
            if probe.network_column().is_some() {
                return probe.network_scan(self.table, self.covering, &mut emit);
            }
            if !probe.partitioned() && (self.covering || self.spatial_order.is_some()) {
                return probe.key_scan(self.table, self.covering, &mut emit);
            }
            return probe.scan(self.table, self.bitmap, &mut emit);
        }
        if let Some(condition) = self.rescan_key(parameters, context)? {
            if let Some(key) = self.spatial_order {
                let mut key = key.clone();
                if let Kind::Binary(_, _, rhs) = &mut key.kind {
                    rhs.kind = Kind::Literal(bind::evaluate(rhs, &[], parameters, context)?);
                }
                if let Some(probe) = gist::Probe::ordered(self.table, Some(&condition), &key) {
                    return probe.key_scan(self.table, self.covering, &mut emit);
                }
            }
            if let Some(probe) = gist::Probe::resolve(self.table, &condition) {
                if !(context.scans.seqscan && probe.single_region_leaf(self.table))
                    && (context.scans.indexscan || probe.partitioned())
                {
                    return probe.scan(self.table, !context.scans.indexscan, &mut emit);
                }
            }
        }
        let Some(index) = &self.index else {
            for row in rows {
                if !emit(row)? {
                    break;
                }
            }
            return Ok(());
        };
        if self.bitmap {
            // Materialize exact tuple bits first. Heap traversal then discards
            // index order and rechecks the condition against the source row.
            let mut bits = vec![0u64; rows.len().div_ceil(64)];
            let mut mark = |position: usize| {
                context.check_timeout()?;
                bits[position / 64] |= 1u64 << (position % 64);
                Ok(())
            };
            if let Access::Pattern(def) = index.access {
                'entry: for &pos in &def.positions {
                    context.check_timeout()?;
                    for condition in &self.conditions {
                        if bind::evaluate(condition, &rows[pos], parameters, context)?
                            != Value::Bool(true)
                        {
                            continue 'entry;
                        }
                    }
                    mark(pos)?;
                }
            } else if let Access::Gin(gin) = index.access {
                if gin.class.is_some() {
                    gin.scalar_positions(self.conditions[0], context, mark)?;
                } else {
                    gin.array_positions(&self.conditions, context, &mut bits)?;
                }
            } else {
                self.positions(index, |pos, _| {
                    mark(pos)?;
                    Ok(true)
                })?;
            }
            for (block, mut word) in bits.into_iter().enumerate() {
                while word != 0 {
                    let pos = block * 64 + word.trailing_zeros() as usize;
                    word &= word - 1;
                    if !emit(&rows[pos])? {
                        return Ok(());
                    }
                }
            }
            return Ok(());
        }
        let mut key_row = if self.covering {
            vec![Value::Null; self.table.columns.len()]
        } else {
            Vec::new()
        };
        if self.covering {
            if let Access::Ordinary(def) = index.access {
                if let Some(groups) = def.groups() {
                    // Group boundaries count duplicates even if deduplication
                    // is disabled and adjacent groups hold the same key.
                    let boundary = |bound| {
                        groups.partition_point(|&(n, _)| (Scalar::Integer(n), false) < bound)
                    };
                    let mut selected = boundary(self.bounds.0)..boundary(self.bounds.1);
                    while let Some(i) = if self.direction == Some(true) {
                        selected.next_back()
                    } else {
                        selected.next()
                    } {
                        let (n, start) = groups[i];
                        let end = groups
                            .get(i + 1)
                            .map_or(def.positions.len(), |&(_, end)| end);
                        key_row[index.column] = Value::Integer(n);
                        for _ in start..end {
                            if !emit(&key_row)? {
                                return Ok(());
                            }
                        }
                    }
                    return Ok(());
                }
                let keys = def.intervals().expect("covering interval index");
                return self.walk(
                    keys,
                    |key| key.as_deref().map_or(Scalar::Null, interval_key),
                    |key| {
                        key_row[index.column] = key.as_deref().map_or(Value::Null, |s| {
                            Value::Scalar(crate::sql::discovery::Kind::Interval, s.into())
                        });
                        emit(&key_row)
                    },
                );
            }
        }
        self.positions(index, |pos, key| {
            if self.covering {
                key_row[index.column] = Value::Integer(key.expect("primary key"));
                emit(&key_row)
            } else {
                emit(&rows[pos])
            }
        })
    }

    fn positions(
        &self,
        index: &Index<'_>,
        mut visit: impl FnMut(usize, Option<i64>) -> Result<bool>,
    ) -> Result<()> {
        let rows = &self.table.rows;
        match index.access {
            Access::Primary => self.walk(
                &rows.primary(index.column),
                |(n, _)| Scalar::Integer(*n),
                |&(n, pos)| visit(pos, Some(n)),
            ),
            Access::Gin(_) | Access::Pattern(_) => unreachable!("bitmap access required"),
            Access::Hash(hash) => {
                let Scalar::Hash(value) = self.bounds.0.0 else {
                    unreachable!("hash equality")
                };
                for pos in hash.matches(value) {
                    if !visit(pos, None)? {
                        break;
                    }
                }
                Ok(())
            }
            Access::Ordinary(definition) => {
                if let Some(groups) = definition.groups() {
                    let lower = |bound| {
                        groups
                            .get(
                                groups
                                    .partition_point(|&(n, _)| (Scalar::Integer(n), false) < bound),
                            )
                            .map_or(definition.positions.len(), |&(_, start)| start)
                    };
                    let start = lower(self.bounds.0);
                    let end = lower(self.bounds.1);
                    let mut entries = definition.positions[start..end.max(start)].iter();
                    while let Some(&pos) = if self.direction == Some(true) {
                        entries.next_back()
                    } else {
                        entries.next()
                    } {
                        if !visit(pos, None)? {
                            break;
                        }
                    }
                    Ok(())
                } else {
                    self.walk(
                        &definition.positions,
                        |&pos| scalar(&rows[pos][index.column]),
                        |&pos| visit(pos, None),
                    )
                }
            }
            Access::Unique => self.walk(
                &rows.unique_positions(index.column),
                |&pos| scalar(&rows[pos][index.column]),
                |&pos| visit(pos, None),
            ),
        }
    }

    fn walk<T>(
        &self,
        entries: &[T],
        key: impl Fn(&T) -> Scalar<'a>,
        mut emit: impl FnMut(&T) -> Result<bool>,
    ) -> Result<()> {
        let (lower, upper) = self.bounds;
        let start = entries.partition_point(|e| (key(e), false) < lower);
        let end = entries.partition_point(|e| (key(e), false) < upper);
        let mut matches = entries[start..end.max(start)].iter();
        let backwards = self.direction == Some(true);
        while let Some(entry) = if backwards {
            matches.next_back()
        } else {
            matches.next()
        } {
            if !emit(entry)? {
                break;
            }
        }
        Ok(())
    }

    fn empty(&self) -> bool {
        self.filters
            .iter()
            .any(|expr| matches!(expr.kind, Kind::Literal(Value::Bool(false))))
    }

    pub(super) fn verbose(
        &self,
        query: &PreparedSelect<'_>,
        context: EvaluationContext,
    ) -> Result<Output> {
        if let Some(scan) = &self.circle {
            return scan.explain(query, self.table, self.name, true, self.count_rows);
        }
        if self.window
            || self.count_rows
            || self.bitmap
            || self.pair.is_some()
            || self.composite.is_some()
            || self.spatial.is_some()
            || self.regex.is_some()
            || self.range.is_some()
            || self.network.is_some()
            || self.disabled
            || !query.order.is_empty()
            || query.count.is_some()
            || query.offset.is_some()
            || self.empty()
            || self.covering
            || !query
                .lookup_catalog
                .and_then(|catalog| catalog.tables.get(self.name))
                .is_some_and(|table| std::ptr::eq(table, self.table))
            || query.plans[0]
                .columns
                .first()
                .and_then(|c| c.qualifier.as_deref())
                != Some(self.name)
        {
            return Err(explain::unsupported());
        }
        let render = |e| explain::typed_expression(e, &query.plans, true, context);
        let mut lines = vec![];
        let target = format!("public.{}", quote(self.name));
        let scan = match &self.index {
            None => format!("Seq Scan on {target}"),
            Some(idx) => format!("Index Scan using {} on {target}", quote(idx.name)),
        };
        explain::node(&mut lines, 0, &scan);
        let outputs = query
            .projections
            .iter()
            .map(render)
            .collect::<Result<Vec<_>>>()?;
        explain::detail(&mut lines, 0, "Output", &outputs.join(", "));
        for (label, terms) in [("Index Cond", &self.conditions), ("Filter", &self.filters)] {
            match terms.as_slice() {
                [] => {}
                [expr] => explain::detail(&mut lines, 0, label, &render(expr)?),
                _ => return Err(explain::unsupported()),
            }
        }
        Ok(explain::output(lines))
    }

    pub(super) fn explain(
        &self,
        query: &PreparedSelect<'_>,
        context: EvaluationContext,
    ) -> Result<Output> {
        if let Some(scan) = &self.circle {
            return scan.explain(query, self.table, self.name, false, self.count_rows);
        }
        let context = context.with_relations(&query.relations);
        let mut lines = Vec::new();
        let mut depth = 0;
        if self.distinct_limit || query.count.is_some() || query.offset.is_some() {
            explain::node(&mut lines, depth, "Limit");
            depth += 1;
        }
        if self.locking {
            explain::node(&mut lines, depth, "LockRows");
            depth += 1;
        }
        if self.ordered_unique {
            explain::node(&mut lines, depth, "Unique");
            depth += 1;
        }
        if !query.order.is_empty() && !self.ordered() {
            explain::sort(&mut lines, depth, query)?;
            depth += 1;
        }
        if self.count_rows {
            explain::node(&mut lines, depth, "Aggregate");
            depth += 1;
        }
        if self.window {
            let key = self.spatial_order.ok_or_else(explain::unsupported)?;
            explain::node(&mut lines, depth, "WindowAgg");
            let expr = explain::expression(key, &query.plans, false)?;
            explain::detail(
                &mut lines,
                depth,
                "Window",
                &format!("w1 AS (ORDER BY {expr} ROWS UNBOUNDED PRECEDING)"),
            );
            depth += 1;
        }
        if self.empty() {
            predicate::empty(&mut lines, depth);
            return Ok(explain::output(lines));
        }
        let mut target = quote(self.name);
        if let Some(alias) = query.plans[0]
            .columns
            .first()
            .and_then(|c| c.qualifier.as_deref())
            .filter(|name| *name != self.name)
        {
            target.push(' ');
            target.push_str(&quote(alias));
        }
        if let Some(scan) = &self.disjunction {
            scan.explain(self.table, &target, &mut lines, depth);
            return Ok(explain::output(lines));
        }
        if let Some(scan) = &self.composite {
            scan.explain(query, &target, &mut lines, depth)?;
            return Ok(explain::output(lines));
        }
        if let Some(scan) = &self.boolean {
            scan.explain(self.table, &target, &mut lines, depth);
            return Ok(explain::output(lines));
        }
        if let Some(scan) = &self.correlated_integer {
            scan.explain(query, &target, &mut lines, depth)?;
            return Ok(explain::output(lines));
        }
        if let Some(scan) = &self.grouped_or {
            scan.explain(query, context, &target, &mut lines, depth)?;
            return Ok(explain::output(lines));
        }
        if let Some(tree) = &self.nested_bitmap {
            tree.explain(query, &target, &mut lines, depth)?;
            return Ok(explain::output(lines));
        }
        if let Some(pair) = &self.pair {
            pair.explain(query, &target, &mut lines, depth)?;
            return Ok(explain::output(lines));
        }
        let commuted = self
            .spatial
            .as_ref()
            .and_then(|p| p.commuted(self.conditions.first()?));
        // The support condition narrows the radix probe. Keep the function
        // in the filter so both bitmap and plain scans evaluate it.
        let prefix = if self.spatial.as_ref().is_some_and(gist::Probe::is_text)
            && let [expr] = self.filters.as_slice()
            && let Kind::Binary(op, a, b) = &expr.kind
            && op == "starts_with"
        {
            Some(Bound {
                kind: Kind::Binary("^@".into(), a.clone(), b.clone()),
                ..(**expr).clone()
            })
        } else {
            None
        };
        let normalized = commuted.as_ref().or(prefix.as_ref()).map(|c| [c]);
        let conditions = normalized
            .as_ref()
            .map_or(self.conditions.as_slice(), |a| a.as_slice());
        if let Some(name) = self
            .index
            .as_ref()
            .map(|i| i.name)
            .or_else(|| self.brin.as_ref().map(|p| p.index.name.as_str()))
            .or_else(|| self.range.as_ref().map(|s| s.name()))
            .or_else(|| self.regex.as_ref().map(|s| s.name()))
            .or_else(|| self.spatial.as_ref().map(|s| s.name()))
            .filter(|_| self.bitmap)
        {
            let recheck_conditions = if self.spatial.as_ref().is_some_and(gist::Probe::partitioned)
            {
                self.conditions.as_slice()
            } else {
                conditions
            };
            explain::node(&mut lines, depth, &format!("Bitmap Heap Scan on {target}"));
            explain::clauses_with_context(
                &mut lines,
                depth,
                "Recheck Cond",
                &recheck_conditions
                    .iter()
                    .filter(|_| prefix.is_none())
                    .chain(&self.rechecks)
                    .copied()
                    .collect::<Vec<_>>(),
                &query.plans,
                context,
            )?;
            explain::clauses_with_context(
                &mut lines,
                depth,
                "Filter",
                &self.filters,
                &query.plans,
                context,
            )?;
            explain::node(
                &mut lines,
                depth + 1,
                &format!("Bitmap Index Scan on {}", quote(name)),
            );
            explain::clauses_with_context(
                &mut lines,
                depth + 1,
                "Index Cond",
                conditions,
                &query.plans,
                context,
            )?;
            if let Some(probe) = &self.regex {
                explain::detail(
                    &mut lines,
                    depth + 1,
                    "Index Cond",
                    &probe.condition(self.table),
                );
            }
            return Ok(explain::output(lines));
        }
        let scan = if let Some(probe) = &self.regex {
            let kind = if self.covering {
                "Index Only Scan"
            } else {
                "Index Scan"
            };
            format!("{kind} using {} on {target}", quote(probe.name()))
        } else if let Some(scan) = &self.range {
            let kind = if scan.covering {
                "Index Only Scan"
            } else {
                "Index Scan"
            };
            format!("{kind} using {} on {target}", quote(scan.name()))
        } else if let Some(probe) = &self.spatial {
            let kind = if self.covering || probe.covers(self.table) {
                "Index Only Scan"
            } else {
                "Index Scan"
            };
            format!("{kind} using {} on {target}", quote(probe.name()))
        } else if let Some(index) = &self.index {
            let kind = if self.covering {
                "Index Only Scan"
            } else {
                "Index Scan"
            };
            let direction = if self.direction == Some(true) {
                " Backward"
            } else {
                ""
            };
            format!("{kind}{direction} using {} on {target}", quote(index.name))
        } else {
            format!("Seq Scan on {target}")
        };
        explain::node(&mut lines, depth, &scan);
        if self.disabled {
            explain::detail(&mut lines, depth, "Disabled", "true");
        }
        explain::clauses_with_context(
            &mut lines,
            depth,
            "Index Cond",
            conditions,
            &query.plans,
            context,
        )?;
        if let Some(probe) = &self.regex
            && probe.bounded()
        {
            explain::detail(
                &mut lines,
                depth,
                "Index Cond",
                &probe.condition(self.table),
            );
        }
        if let Some((slot, strict, ip)) = self.network {
            let key = quote(&self.table.columns[slot].name);
            let op = if strict { ">" } else { ">=" };
            let lo = ip.network().output(false);
            let hi = ip.broadcast().host().output(false);
            explain::detail(
                &mut lines,
                depth,
                "Index Cond",
                &format!("(({key} {op} '{lo}'::inet) AND ({key} <= '{hi}'::inet))"),
            );
        }
        if let Some(key) = self.spatial_order {
            explain::detail(
                &mut lines,
                depth,
                "Order By",
                &explain::expression(key, &query.plans, false)?,
            );
        }
        explain::clauses_with_context(
            &mut lines,
            depth,
            "Filter",
            &self.filters,
            &query.plans,
            context,
        )?;
        Ok(explain::output(lines))
    }
}

impl PreparedSelect<'_> {
    pub(in crate::sql) fn explain_cached(&self, context: EvaluationContext) -> Result<Output> {
        Plan::build(self, context.scans)
            .ok_or_else(explain::unsupported)?
            .explain(self, context)
    }

    pub(in crate::sql) fn cached_cost(&self, context: EvaluationContext) -> f64 {
        let Some(plan) = Plan::build(self, context.scans) else {
            return 1.0;
        };
        let rows = plan.table.rows.len().max(1);
        if let Some(index) = plan.index
            && let Access::Ordinary(def) = index.access
            && let ((Scalar::Integer(n), false), (Scalar::Integer(end), true)) = plan.bounds
            && n == end
            && let Some(hits) = def.integer_hits(n)
        {
            return (rows.ilog2() as usize + 3 * hits) as f64;
        }
        rows as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{parser::parse, run};

    #[test]
    fn range_walk_seeks_and_stops_after_the_first_requested_key() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE t (key int)", &mut catalog).unwrap();
        run(
            "INSERT INTO t SELECT i FROM generate_series(1024,1,-1) i",
            &mut catalog,
        )
        .unwrap();
        run("CREATE INDEX idx ON t (key)", &mut catalog).unwrap();
        let Statement::Select(stmt) =
            parse("SELECT key FROM t WHERE key>200 AND key<800 ORDER BY key DESC LIMIT 1").unwrap()
        else {
            panic!()
        };
        let query = prepare_select(stmt, &catalog).unwrap();
        let plan = Plan::build(&query, Default::default()).unwrap();
        let Access::Ordinary(entries) = plan.index.as_ref().unwrap().access else {
            panic!()
        };
        let entries = &entries.positions;
        let steps = std::cell::Cell::new(0);
        let mut visited = Vec::new();
        plan.walk(
            entries,
            |&pos| {
                steps.set(steps.get() + 1);
                let Value::Integer(n) = plan.table.rows[pos][0] else {
                    panic!()
                };
                Scalar::Integer(n)
            },
            |&pos| {
                visited.push(plan.table.rows[pos][0].clone());
                Ok(false)
            },
        )
        .unwrap();
        assert!(steps.get() <= 24);
        assert_eq!(visited, [Value::Integer(799)]);
    }
}
