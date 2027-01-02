//! Array and multirange unnest, input diagnostics and named SQL outputs in FROM. Functions
//! may reference preceding sources with or without an explicit LATERAL.
use super::*;
use crate::sql::parser::TableFunction;

use crate::sql::routines::row_filter;

struct Lookup {
    filter: row_filter::Filter,
    rows: rows::Rows,
    strict: bool,
}

pub(super) struct Plan {
    lookup: Option<Box<Lookup>>,
    function: TableFunction,
    dynamic: Option<Box<crate::sql::parser::function::Dynamic>>,
    values: Option<(Vec<Bound>, bool)>,
    pub(super) args: Vec<Bound>,
    pub(super) input_filter: Option<Bound>,
    width: usize,
    pub(super) after_group: bool,
    pub(super) target_widths: Vec<usize>,
    setof: bool,
    pub(super) lateral: bool,
}

// Whole-source references to scalar FROM functions return their value.
// An ordinary one-column table still yields a composite row.
pub(super) fn scalar_sources<'a>(
    plans: impl IntoIterator<Item = &'a SourcePlan<'a>>,
) -> Vec<usize> {
    fn collect(plan: &SourcePlan, start: usize, result: &mut Vec<usize>) {
        match &plan.kind {
            SourceKind::TableFunction(f)
                if f.width == 1
                    && !matches!(plan.columns[0].ty, Type::Record | Type::Composite(_)) =>
            {
                result.push(start)
            }
            SourceKind::Join(left, right, ..) => {
                collect(left, start, result);
                collect(right, start + left.columns.len(), result);
            }
            _ => {}
        }
    }
    let mut result = Vec::new();
    let mut start = 0;
    for plan in plans {
        collect(plan, start, &mut result);
        start += plan.columns.len();
    }
    result
}

fn integer_function<'a>(
    name: &str,
    context: BindingContext<'a>,
) -> Option<&'a crate::sql::routines::Definition> {
    if !context.search_path.public_visible(None) {
        return None;
    }
    let registry = context.routines?;
    let oid = registry.resolve_signature("public", name, &[Type::Int4])?;
    let def = &registry.definitions[&oid];
    if !def.sql.as_ref()?.integer_values() || registry.named("public", name).count() != 1 {
        return None;
    }
    Some(def)
}

pub(super) fn expand_integer_target(query: &mut Select, context: BindingContext) {
    use crate::sql::parser::ExprKind;
    let [Item::Expr(expr, _)] = query.items.as_mut_slice() else {
        return;
    };
    let ExprKind::Call(name, args) = &mut expr.kind else {
        return;
    };
    if !query.sources.is_empty()
        || query.filter.is_some()
        || args.len() != 1
        || integer_function(name, context).is_none()
    {
        return;
    }
    // The source owns the call and evaluates its argument once. Projection,
    // ORDER BY and LIMIT then operate on the emitted rows.
    query.sources.push(Source::TableFunction(
        TableFunction::Routine(name.clone()),
        std::mem::take(args),
        name.clone(),
        vec![],
    ));
    expr.kind = ExprKind::Column(Some(name.clone()), name.clone());
}

pub(super) fn formatted<'a>(
    format: &crate::sql::parser::local_sql::Formatted,
    sig: &crate::sql::routines::Signature,
    args: Vec<Expr>,
    (alias, labels): (String, Vec<String>),
    catalog: &'a Catalog,
    qualifiers: &mut BTreeSet<String>,
    context: BindingContext,
) -> Result<SourcePlan<'a>> {
    // Binding a derived source requires the relation names at plan time.
    // Never recursively expand dynamically generated function calls.
    fn relation(source: &Source) -> bool {
        match source {
            Source::Table(..) | Source::Only(..) => true,
            Source::Join(left, right, ..) | Source::Using(left, right, ..) => {
                relation(left) && relation(right)
            }
            _ => false,
        }
    }
    let unsupported = || SqlError::new("0A000", "unsupported formatted RETURN QUERY");
    let inputs = args
        .into_iter()
        .map(|a| match a.kind {
            crate::sql::parser::ExprKind::Literal(
                v @ Value::Text(_),
                Type::Text | Type::Unknown,
            ) => Ok(v),
            _ => Err(unsupported()),
        })
        .collect::<Result<Vec<_>>>()?;
    let evaluation = EvaluationContext {
        enums: Some(catalog.enum_types()),
        search_path: context.search_path,
        ..Default::default()
    };
    let Statement::Select(query) = format.render(&inputs, evaluation)? else {
        return Err(unsupported());
    };
    if query.sources.is_empty()
        || !query.sources.iter().all(relation)
        || !query.unions.is_empty()
        || !query.memberships.is_empty()
    {
        return Err(unsupported());
    }
    if labels.len() > sig.outputs.len() {
        return Err(SqlError::new("42P10", "too many column aliases"));
    }
    let names = sig
        .outputs
        .iter()
        .enumerate()
        .map(|(i, o)| labels.get(i).unwrap_or(&o.name).clone())
        .collect();
    let plan = bind_derived(
        query,
        Some(alias),
        crate::sql::parser::DerivedMode::Table,
        names,
        catalog,
        qualifiers,
        context,
    )?;
    if plan
        .columns
        .iter()
        .map(|c| c.ty)
        .ne(sig.outputs.iter().map(|o| o.ty))
    {
        return Err(SqlError::new(
            "42804",
            "structure of query does not match function result type",
        ));
    }
    Ok(plan)
}

pub(super) fn plan<'a>(
    function: TableFunction,
    args: Vec<Expr>,
    alias: String,
    labels: Vec<String>,
    preceding: &[Column],
    context: BindingContext,
    catalog: &Catalog,
) -> Result<SourcePlan<'a>> {
    let lateral = args
        .iter()
        .any(|expr| bind::variable_position(expr).is_some());
    let column = |name: &str, ty| Column {
        qualifier: None,
        name: name.into(),
        ty,
    };
    let mut setof = false;
    let mut lookup = None;
    let mut dynamic = None;
    let mut values = None;
    let (mut columns, args) = match (&function, args.as_slice()) {
        (TableFunction::CatalogForeignKeys, []) => {
            let names = Type::Array(crate::sql::array::Element::Text);
            (
                vec![
                    column("fktable", Type::Regclass),
                    column("fkcols", names),
                    column("pktable", Type::Regclass),
                    column("pkcols", names),
                    column("is_array", Type::Bool),
                    column("is_opt", Type::Bool),
                ],
                vec![],
            )
        }
        (TableFunction::Routine(name), [expr])
            if context.search_path.public_visible(None)
                && let Some((_, def)) = catalog
                    .routines
                    .named("public", name)
                    .find(|(_, d)| d.sql.as_ref().is_some_and(row_filter::eligible))
                && let Some(sig) = &def.sql =>
        {
            if catalog.routines.named("public", name).count() != 1 {
                return Err(SqlError::new(
                    "0A000",
                    "overloaded row functions are unsupported",
                ));
            }
            let filter = row_filter::compile(def, sig, catalog.enum_types())?;
            let table = catalog
                .tables
                .get(&filter.table)
                .ok_or_else(|| SqlError::new("42P01", "unknown SQL function source"))?;
            if catalog
                .tables
                .values()
                .any(|t| t.parents.contains(&filter.table))
                || catalog.is_foreign_table(&filter.table)
                || catalog.materialized(&filter.table)
                || catalog.partitioned(&filter.table)
            {
                return Err(SqlError::new("0A000", "unsupported row function source"));
            }
            let arg = bind::bind_with_context(expr, preceding, context)?;
            let target = sig.args[0].1;
            if !matches!(target, Type::Text | Type::Composite(_)) {
                return Err(SqlError::new("0A000", "unsupported row function argument"));
            }
            let arg = bind::coerce_with_context(arg, target, context)?;
            lookup = Some(Box::new(Lookup {
                filter,
                rows: table.rows.clone(),
                strict: sig.strict,
            }));
            setof = true;
            (
                table
                    .columns
                    .iter()
                    .map(|c| column(&c.name, c.ty))
                    .collect(),
                vec![arg],
            )
        }
        (TableFunction::Routine(name), [expr])
            if let Some(def) = integer_function(name, context) =>
        {
            let arg = bind::bind_with_context(expr, preceding, context)?;
            if !matches!(arg.ty, Type::Int4 | Type::Int2 | Type::Unknown) {
                return Err(SqlError::new(
                    "42883",
                    "integer function requires an integer argument",
                ));
            }
            let arg = bind::coerce_with_context(arg, Type::Int4, context)?;
            values = Some((
                crate::sql::parser::function::integer_values(&def.body)?,
                def.sql.as_ref().unwrap().strict,
            ));
            setof = true;
            (vec![column(&alias, Type::Int4)], vec![arg])
        }
        (TableFunction::Routine(name), [expr])
            if context.search_path.public_visible(None)
                && let Some(registry) = context.routines
                && let Some(oid) = registry.resolve_signature("public", name, &[Type::Text])
                && let def = &registry.definitions[&oid]
                && let Some(sig) = def.sql.as_ref().filter(|sig| sig.setof && sig.plpgsql) =>
        {
            dynamic = Some(Box::new(crate::sql::parser::function::dynamic(
                &def.body, sig,
            )?));
            setof = true;
            let label = sig
                .outputs
                .first()
                .map_or(alias.as_str(), |o| o.name.as_str());
            (
                vec![column(label, sig.result)],
                vec![bind_text_argument(expr, preceding, context)?],
            )
        }
        (TableFunction::Routine(name), exprs) => {
            let args = exprs
                .iter()
                .map(|arg| bind::bind_with_context(arg, preceding, context))
                .collect::<Result<_>>()?;
            let (call, columns, returns_set) =
                crate::sql::routines::bind_from(name, args, context)?;
            setof = returns_set;
            (columns, vec![call])
        }
        (TableFunction::RegexpMatches | TableFunction::RegexpSplitToTable, [_, _] | [_, _, _]) => {
            let output = if matches!(function, TableFunction::RegexpMatches) {
                Type::Array(crate::sql::array::Element::Text)
            } else {
                Type::Text
            };
            let args = args
                .iter()
                .map(|expr| bind_text_argument(expr, preceding, context))
                .collect::<Result<_>>()?;
            (vec![column(&alias, output)], args)
        }
        (TableFunction::UnnestOrdinality, [expr]) => {
            let arg = bind::bind_with_context(expr, preceding, context)?;
            if !matches!(arg.ty, Type::Array(_)) {
                return Err(SqlError::new("0A000", "WITH ORDINALITY requires an array"));
            }
            (
                vec![
                    column(&alias, element(arg.ty)?),
                    column("ordinality", Type::Int8),
                ],
                vec![arg],
            )
        }
        (TableFunction::Unnest, [expr]) => {
            let arg = bind::bind_with_context(expr, preceding, context)?;
            if arg.ty == Type::TsVector {
                (
                    vec![
                        column("lexeme", Type::Text),
                        column("positions", Type::Array(crate::sql::array::Element::Int2)),
                        column("weights", Type::Array(crate::sql::array::Element::Text)),
                    ],
                    vec![arg],
                )
            } else {
                (vec![column(&alias, element(arg.ty)?)], vec![arg])
            }
        }
        (TableFunction::InputErrorInfo, [input, datatype]) => (
            ["message", "detail", "hint", "sql_error_code"]
                .into_iter()
                .map(|name| column(name, Type::Text))
                .collect(),
            vec![
                bind_text_argument(input, preceding, context)?,
                bind_text_argument(datatype, preceding, context)?,
            ],
        ),
        (TableFunction::Unnest | TableFunction::UnnestOrdinality, [_, _, ..]) => {
            return Err(SqlError::new(
                "0A000",
                "multiple arrays in unnest are unsupported",
            ));
        }
        _ => {
            return Err(SqlError::new(
                "42883",
                "unsupported table function signature",
            ));
        }
    };
    label_derived(&mut columns, &Some(alias), labels)?;
    let width = columns.len();
    Ok(SourcePlan {
        columns,
        kind: SourceKind::TableFunction(Plan {
            function,
            lookup,
            dynamic,
            values,
            input_filter: None,
            after_group: false,
            target_widths: Vec::new(),
            width,
            setof,
            args,
            lateral,
        }),
    })
}

pub(super) fn element(ty: Type) -> Result<Type> {
    let ty = ty.domain_base();
    if let Some(vector) = crate::sql::discovery::vector_element(ty) {
        return Ok(vector.ty());
    }
    match ty {
        Type::TsVector => Ok(Type::Record),
        Type::Array(element) => Ok(element.ty()),
        Type::Int4MultiRange | Type::MultiRange(_) => {
            Ok(crate::sql::ranges::multirange::component_type(ty))
        }
        _ => Err(SqlError::new(
            "42883",
            "unnest requires an array or multirange",
        )),
    }
}

// Target-list functions run together after WHERE. Their output slots are
// private to the projection, so they cannot leak into star expansion.
pub(super) fn targets<'a>(
    targets: Vec<Vec<Bound>>,
    input_filter: Option<Bound>,
    after_group: bool,
) -> Result<SourcePlan<'a>> {
    let mut columns = Vec::new();
    let mut args = Vec::new();
    let mut target_widths = Vec::new();
    for target in targets {
        // A single argument is an unnest input. Typed series always
        // have two to four arguments, with the result type of the first.
        let (name, ty) = if let [arg] = target.as_slice() {
            ("unnest", element(arg.ty)?)
        } else {
            ("generate_series", target[0].ty)
        };
        columns.push(Column {
            qualifier: None,
            name: name.into(),
            ty,
        });
        target_widths.push(target.len());
        args.extend(target);
    }
    Ok(SourcePlan {
        columns,
        kind: SourceKind::TableFunction(Plan {
            function: TableFunction::Unnest,
            lookup: None,
            dynamic: None,
            values: None,
            width: target_widths.len(),
            target_widths,
            after_group,
            args,
            lateral: true,
            setof: false,
            input_filter,
        }),
    })
}

fn expand_targets(
    args: &[Bound],
    widths: &[usize],
    ordinality: bool,
    input: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Vec<Vec<Value>>> {
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut bytes = 0;
    let width = if widths.is_empty() {
        args.len()
    } else {
        widths.len()
    };
    let mut start = 0;
    for i in 0..width {
        let size = widths.get(i).copied().unwrap_or(1);
        let target = &args[start..start + size];
        start += size;
        let values = if let [arg] = target {
            match bind::evaluate(arg, input, parameters, context)? {
                Value::Null => Vec::new(),
                Value::Array(array) => array.values,
                Value::TsVector(v) => crate::sql::tsvector::edit::rows(v)
                    .into_iter()
                    .map(|row| {
                        crate::sql::record::build(
                            [
                                Type::Text,
                                Type::Array(crate::sql::array::Element::Int2),
                                Type::Array(crate::sql::array::Element::Text),
                            ]
                            .into_iter()
                            .zip(row)
                            .map(Ok),
                            context,
                        )
                    })
                    .collect::<Result<_>>()?,
                Value::Scalar(kind, text)
                    if crate::sql::discovery::vector_element(Type::Scalar(kind)).is_some() =>
                {
                    crate::sql::discovery::vector_values(&text)?
                }
                value @ (Value::MultiRange(_) | Value::Int4MultiRange(_)) => {
                    crate::sql::ranges::multirange::components(value)?
                }
                _ => return Err(SqlError::new("XX000", "invalid unnest input")),
            }
        } else {
            let mut values = Vec::new();
            series::visit(target, input, parameters, context, MAX_ROWS, |value| {
                values.push(value);
                Ok(())
            })?;
            values
        };
        if values.len() > MAX_ROWS {
            return Err(limit("unnest row limit exceeded"));
        }
        while rows.len() < values.len() {
            let row_width = width + usize::from(ordinality);
            bytes = write::budget(bytes, row_width * std::mem::size_of::<Value>())?;
            let mut row = vec![Value::Null; row_width];
            if ordinality {
                row[width] = Value::Integer(rows.len() as i64 + 1);
            }
            rows.push(row);
        }
        for (row, value) in rows.iter_mut().zip(values) {
            bytes = write::budget(bytes, value.bytes().saturating_sub(Value::Null.bytes()))?;
            row[i] = value;
        }
    }
    Ok(rows)
}

// Only duplicate comparisons whose operands cannot fail or change on
// recheck. A predicate on the function output needs the joined row.
fn outer_comparison(filter: &Bound, width: usize) -> bool {
    let Kind::Binary(op, a, b) = &filter.kind else {
        return false;
    };
    let column_literal = |x: &Bound, y: &Bound| {
        matches!(x.kind, Kind::Column(i) if i < width) && matches!(y.kind, Kind::Literal(_))
    };
    matches!(op.as_str(), "=" | "!=" | "<>" | "<" | ">" | "<=" | ">=")
        && matches!(a.ty, Type::Int2 | Type::Int4 | Type::Int8 | Type::Text)
        && a.ty == b.ty
        && (column_literal(a, b) || column_literal(b, a))
}

impl Plan {
    pub(super) fn expand(
        &self,
        inputs: Vec<Vec<Value>>,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Vec<Vec<Value>>> {
        let mut results = Vec::new();
        self.visit(&inputs, None, parameters, context, &mut |row| {
            results.push(row);
            Ok(true)
        })?;
        Ok(results)
    }

    pub(super) fn visit(
        &self,
        inputs: &[Vec<Value>],
        filter: Option<&Bound>,
        parameters: &[Value],
        context: EvaluationContext,
        visit: &mut dyn FnMut(Vec<Value>) -> Result<bool>,
    ) -> Result<()> {
        let mut bytes = 0;
        let mut candidates = 0;
        for input in inputs {
            context.check_timeout()?;
            if matches!(filter, Some(f) if outer_comparison(f,input.len())
                && bind::evaluate(f, input, parameters, context)? != Value::Bool(true))
            {
                continue;
            }
            let width = input.iter().map(Value::bytes).sum::<usize>();
            for values in self.rows(input, parameters, context)? {
                if candidates == MAX_ROWS {
                    return Err(limit("cross join row limit exceeded"));
                }
                bytes = write::budget(
                    bytes,
                    width + values.iter().map(Value::bytes).sum::<usize>(),
                )?;
                let mut row = input.clone();
                row.extend(values);
                candidates += 1;
                if !visit(row)? {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    pub(super) fn rows(
        &self,
        input: &[Value],
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Vec<Vec<Value>>> {
        let args = &self.args;
        if matches!(self.function, TableFunction::CatalogForeignKeys) {
            let columns = |names: &str| {
                super::reloptions::array(&names.split(", ").map(str::to_owned).collect::<Vec<_>>())
            };
            return Ok(crate::sql::catalog_fk_data::KEYS
                .iter()
                .map(|&(fk, cols, pk, refs, array, opt)| {
                    vec![
                        Value::Relation(fk),
                        columns(cols),
                        Value::Relation(pk),
                        columns(refs),
                        Value::Bool(array),
                        Value::Bool(opt),
                    ]
                })
                .collect());
        }
        if matches!(self.function, TableFunction::Routine(_)) {
            let value = bind::evaluate(&args[0], input, parameters, context)?;
            if let Some(plan) = &self.lookup {
                if context.role_oid.is_some_and(|oid| oid != 10) {
                    return Err(SqlError::new(
                        "0A000",
                        "row function role switching is unsupported",
                    ));
                }
                if plan.strict && value == Value::Null {
                    return Ok(Vec::new());
                }
                let mut result = Vec::new();
                let mut bytes = 0;
                for row in plan.rows.iter() {
                    context.check_timeout()?;
                    let other = match (&plan.filter.operand, &value) {
                        (row_filter::Operand::Column(i), _) => &row[*i],
                        (row_filter::Operand::Input, _) => &value,
                        (row_filter::Operand::Field(i), Value::Record(r)) => {
                            r.field(*i + 1)
                                .ok_or_else(|| {
                                    SqlError::new("42804", "missing function argument field")
                                })?
                                .1
                        }
                        (row_filter::Operand::Field(_), Value::Null) => continue,
                        _ => return Err(SqlError::new("42804", "expected a row argument")),
                    };
                    if *other != Value::Null && *other == row[plan.filter.key] {
                        if result.len() == MAX_ROWS {
                            return Err(limit("row function result limit exceeded"));
                        }
                        bytes = write::budget(bytes, row.iter().map(Value::bytes).sum())?;
                        result.push(row.clone());
                    }
                }
                return Ok(result);
            }
            if let Some((expressions, strict)) = &self.values {
                if *strict && value == Value::Null {
                    return Ok(Vec::new());
                }
                return expressions
                    .iter()
                    .map(|expr| {
                        context.check_timeout()?;
                        Ok(vec![bind::evaluate(
                            expr,
                            &[],
                            std::slice::from_ref(&value),
                            context,
                        )?])
                    })
                    .collect();
            }
            if let Some(body) = &self.dynamic {
                return dynamic::execute(body, value, context);
            }
            let row = match value {
                Value::Null if self.setof => return Ok(Vec::new()),
                Value::Null => vec![Value::Null; self.width],
                value if self.width == 1 && !self.setof => vec![value],
                Value::Record(record) if record.len() == self.width => (1..=self.width)
                    .map(|i| record.field(i).expect("checked record width").1.clone())
                    .collect(),
                _ => {
                    return Err(SqlError::new(
                        "42804",
                        "SQL function returned an invalid row",
                    ));
                }
            };
            return Ok(vec![row]);
        }
        if matches!(
            self.function,
            TableFunction::RegexpMatches | TableFunction::RegexpSplitToTable
        ) {
            let values = args
                .iter()
                .map(|arg| bind::evaluate(arg, input, parameters, context))
                .collect::<Result<Vec<_>>>()?;
            let rows = crate::sql::text_search_fields::search::rows(&self.function, &values)?;
            return Ok(rows.into_iter().map(|value| vec![value]).collect());
        }
        if matches!(
            self.function,
            TableFunction::Unnest | TableFunction::UnnestOrdinality
        ) {
            if let Some(filter) = &self.input_filter {
                if bind::evaluate(filter, input, parameters, context)? != Value::Bool(true) {
                    return Ok(Vec::new());
                }
            }
            if args.len() == 1 && self.width == 3 && args[0].ty == Type::TsVector {
                return match bind::evaluate(&args[0], input, parameters, context)? {
                    Value::Null => Ok(Vec::new()),
                    Value::TsVector(v) => Ok(crate::sql::tsvector::edit::rows(v)),
                    _ => Err(SqlError::new("XX000", "invalid tsvector unnest input")),
                };
            }
            return expand_targets(
                args,
                &self.target_widths,
                matches!(self.function, TableFunction::UnnestOrdinality),
                input,
                parameters,
                context,
            );
        }

        let failure = match (
            text_argument(&args[0], input, parameters, context)?,
            text_argument(&args[1], input, parameters, context)?,
        ) {
            (Some(input), Some(datatype)) => {
                let ty = crate::sql::parser::parse_type_name_with_path(
                    &datatype,
                    context
                        .enums
                        .unwrap_or_else(|| crate::sql::enums::empty_registry()),
                    context.search_path,
                )?;
                let result = cast_context(Value::Text(input), Type::Unknown, ty, false, context);
                // pgvector input raises hard errors instead of using ErrorSaveContext.
                if matches!(ty, Type::Halfvec(_) | Type::Vector(_))
                    || ty == Type::Regtype
                        && result
                            .as_ref()
                            .is_err_and(|e| matches!(e.code, "42601" | "22023"))
                {
                    result?;
                    None
                } else {
                    result.err()
                }
            }
            _ => None,
        };
        let row = match failure {
            Some(error) if matches!(error.code, "0A000" | "54001") => return Err(error),
            Some(error) => vec![
                Value::Text(error.message),
                error.detail.map_or(Value::Null, |s| Value::Text(s.into())),
                error.hint.map_or(Value::Null, |s| Value::Text(s.into())),
                Value::Text(error.code.into()),
            ],
            None => vec![Value::Null; 4],
        };
        Ok(vec![row])
    }
}
fn bind_text_argument(expr: &Expr, columns: &[Column], context: BindingContext) -> Result<Bound> {
    let bound = bind::bind_with_context(expr, columns, context)?;
    if ![Type::Text, Type::Name, Type::Char, Type::Unknown].contains(&bound.ty.string_cast_type()) {
        return Err(SqlError::new("42883", "function requires text arguments"));
    }
    bind::coerce(bound, Type::Text)
}
fn text_argument(
    bound: &Bound,
    input: &[Value],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<Option<String>> {
    match bind::evaluate(bound, input, parameters, context)? {
        Value::Text(text) => Ok(Some(text)),
        Value::Null => Ok(None),
        _ => unreachable!("text argument bound above"),
    }
}
