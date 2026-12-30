use super::*;
use crate::sql::{hash_functions, parser::SampleMethod};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Projection {
    Direct,
    LateralRows,
    LateralCount,
}

pub(super) struct Plan<'a> {
    pub(super) projection: Projection,
    pub(super) input: SourceKind<'a>,
    pub(super) method: SampleMethod,
    pub(super) percent: Bound,
    pub(super) repeat: Option<Bound>,
    partitioned: bool,
}

pub(super) fn bind<'a>(
    input: SourceKind<'a>,
    name: &RelationName,
    method: SampleMethod,
    args: Vec<Expr>,
    columns: &[Column],
    context: BindingContext,
    catalog: &Catalog,
) -> Result<SourceKind<'a>> {
    if !matches!(input, SourceKind::Table(..) | SourceKind::Inherited(..))
        || !catalog.tables.contains_key(&name.name)
    {
        return Err(SqlError::new(
            "0A000",
            "TABLESAMPLE clause can only be applied to tables and materialized views",
        )
        .at(name.position.unwrap_or(1)));
    }
    if !(1..=2).contains(&args.len()) {
        return Err(limit("invalid TABLESAMPLE arguments"));
    }
    let argument = |e: &Expr, ty| {
        bind::coerce_with_context(bind::bind_with_context(e, columns, context)?, ty, context)
    };
    Ok(SourceKind::Sample(Box::new(Plan {
        projection: Projection::Direct,
        input,
        method,
        percent: argument(&args[0], Type::Float4)?,
        repeat: args.get(1).map(|e| argument(e, Type::Float8)).transpose()?,
        partitioned: catalog.partitioned(&name.name),
    })))
}

pub(super) struct Sampler {
    seed: u32,
    cutoff: u64,
    per_tuple: bool,
}

impl Sampler {
    pub(super) fn accept(&self, (block, offset): heap::Tid) -> bool {
        // SYSTEM hashes (block, seed), BERNOULLI hashes (block, offset, seed).
        // The pinned PostgreSQL build uses little-endian 32-bit words.
        let mut key = [0; 12];
        key[..4].copy_from_slice(&block.to_le_bytes());
        let end = if self.per_tuple {
            key[4..8].copy_from_slice(&u32::from(offset).to_le_bytes());
            12
        } else {
            8
        };
        key[end - 4..end].copy_from_slice(&self.seed.to_le_bytes());
        u64::from(hash_partition::lookup(&key[..end], 0) as u32) < self.cutoff
    }
}

impl Plan<'_> {
    pub(super) fn finish(&mut self) -> Result<()> {
        crate::sql::inference::finish(&mut self.percent)?;
        if let Some(seed) = &mut self.repeat {
            crate::sql::inference::finish(seed)?;
        }
        Ok(())
    }
    pub(super) fn rows(
        &self,
        outer: &[Value],
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Vec<Vec<Value>>> {
        self.scan(outer, parameters, context, self.seed()?)
    }
    fn seed(&self) -> Result<u32> {
        if self.repeat.is_none() {
            random_seed()
        } else {
            Ok(0)
        }
    }
    fn scan(
        &self,
        outer: &[Value],
        parameters: &[Value],
        context: EvaluationContext,
        default_seed: u32,
    ) -> Result<Vec<Vec<Value>>> {
        let Value::Float4(pct) = bind::evaluate(&self.percent, outer, parameters, context)? else {
            return Err(SqlError::new(
                "2202H",
                "TABLESAMPLE parameter cannot be null",
            ));
        };
        let seed = if let Some(seed) = &self.repeat {
            let Value::Float8(x) = bind::evaluate(seed, outer, parameters, context)? else {
                return Err(SqlError::new(
                    "2202G",
                    "TABLESAMPLE REPEATABLE parameter cannot be null",
                ));
            };
            hash_functions::float(x.get(), 0) as u32
        } else {
            default_seed
        };
        if !(0.0..=100.0).contains(&pct.get()) {
            return Err(SqlError::new(
                "2202H",
                "sample percentage must be between 0 and 100",
            ));
        }
        // A 100% cutoff is 2^32, one above every possible hash.
        let sampler = Sampler {
            seed,
            cutoff: (4294967296.0 * f64::from(pct.get()) / 100.0).round_ties_even() as u64,
            per_tuple: matches!(self.method, SampleMethod::Bernoulli),
        };
        match &self.input {
            SourceKind::Table(table, _) => {
                let layout = table.layout();
                let mut rows = Vec::new();
                let mut bytes = 0;
                for (row, &tid) in table.rows.iter().zip(&layout.live) {
                    context.check_timeout()?;
                    if sampler.accept(tid) {
                        if rows.len() == MAX_ROWS {
                            return Err(limit("sample row limit exceeded"));
                        }
                        bytes = write::budget(bytes, row.iter().map(Value::bytes).sum())?;
                        rows.push(row.clone());
                    }
                }
                Ok(rows)
            }
            SourceKind::Inherited(parts) => inheritance::scan(parts, Some(&sampler)),
            _ => unreachable!(),
        }
    }
}

impl SampleMethod {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Bernoulli => "bernoulli",
            Self::System => "system",
        }
    }
}

pub(super) fn constant(e: &Bound) -> bool {
    match &e.kind {
        Kind::Literal(_) => true,
        Kind::Cast(child, _) | Kind::UnaryMinus(child) => constant(child),
        Kind::Binary(op, left, right) if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
            constant(left) && constant(right)
        }
        _ => false,
    }
}

pub(super) fn explain(
    query: &PreparedSelect<'_>,
    context: EvaluationContext,
) -> Result<Option<Output>> {
    use super::explain::{detail, node, output, unsupported};
    use crate::sql::regclass::quote;
    if let Some(plan) = sample_group::Plan::build(query, context.scans.hashagg) {
        return plan.explain(query, context).map(Some);
    }
    let [
        SourcePlan {
            kind: SourceKind::Sample(plan),
            columns,
        },
    ] = query.plans.as_slice()
    else {
        return Ok(None);
    };
    if query.filter.is_some()
        || !query.order.is_empty()
        || !query.group_by.is_empty()
        || query.distinct
        || query.having.is_some()
        || query.count.is_some()
        || query.offset.is_some()
        || query.union.is_some()
        || !query.memberships.is_empty()
        || query.window.is_some()
    {
        return Err(unsupported());
    }
    let value = |e: &Bound| {
        if !constant(e) {
            return Err(unsupported());
        }
        let v = bind::evaluate(e, &[], &[], context)?
            .wire_with_context(context)
            .ok_or_else(unsupported)?;
        Ok(format!("'{v}'::{}", e.ty.display_name()))
    };
    let mut description = format!("{} ({})", plan.method.name(), value(&plan.percent)?);
    if let Some(seed) = &plan.repeat {
        description.push_str(&format!(" REPEATABLE ({})", value(seed)?));
    }
    let mut lines = Vec::new();
    let mut depth = 0;
    if !query.aggregates.is_empty() {
        node(&mut lines, depth, "Aggregate");
        depth += 1;
    }
    let qualifier = columns
        .first()
        .and_then(|col| col.qualifier.as_deref())
        .ok_or_else(unsupported)?;
    let scan = |lines: &mut Vec<String>, name: &str, alias: &str, depth| {
        let mut title = format!("Sample Scan on {}", quote(name));
        if name != alias {
            title.push(' ');
            title.push_str(&quote(alias));
        }
        node(lines, depth, &title);
        detail(lines, depth, "Sampling", &description);
    };
    match &plan.input {
        SourceKind::Table(_, name) => scan(&mut lines, name, qualifier, depth),
        SourceKind::Inherited(parts) => {
            node(&mut lines, depth, "Append");
            for (index, part) in parts.iter().enumerate().skip(usize::from(plan.partitioned)) {
                scan(
                    &mut lines,
                    &part.name,
                    &format!("{qualifier}_{}", index + usize::from(!plan.partitioned)),
                    depth + 1,
                );
            }
        }
        _ => return Err(unsupported()),
    }
    Ok(Some(output(lines)))
}

fn random_seed() -> Result<u32> {
    let mut bytes = [0; 4];
    getrandom::fill(&mut bytes)
        .map_err(|_| SqlError::new("58000", "could not generate sample seed"))?;
    Ok(u32::from_ne_bytes(bytes))
}

pub(super) fn lateral<'a>(
    mut query: Select,
    alias: Option<String>,
    labels: Vec<String>,
    outer: &[Column],
    context: BindingContext,
    catalog: &'a Catalog,
) -> Result<SourcePlan<'a>> {
    use crate::sql::parser::ExprKind;
    let unsupported = || SqlError::new("0A000", "unsupported lateral sample query");
    if query.filter.is_some()
        || query.having.is_some()
        || query.offset.is_some()
        || query.limit.is_some()
        || !query.order.is_empty()
        || !query.group_by.is_empty()
        || query.distinct
        || !query.unions.is_empty()
        || !query.memberships.is_empty()
    {
        return Err(unsupported());
    }
    let Some(Source::Sample(name, _, method, args)) = query.sources.pop() else {
        return Err(unsupported());
    };
    let table = table_with_path(catalog, &name, context.search_path)?;
    let input = inheritance::source(catalog, &name.name, table, false)?;
    let mut kind = bind(input, &name, method, args, outer, context, catalog)?;
    let SourceKind::Sample(plan) = &mut kind else {
        unreachable!()
    };
    let mut columns = match query.items.as_slice() {
        [Item::Star(None)] => {
            plan.projection = Projection::LateralRows;
            table.columns.clone()
        }
        [
            Item::Expr(
                Expr {
                    kind: ExprKind::Call(f, args),
                    ..
                },
                label,
            ),
        ] if f == "count" && args.is_empty() => {
            plan.projection = Projection::LateralCount;
            vec![Column {
                qualifier: None,
                name: label.clone().unwrap_or_else(|| f.clone()),
                ty: Type::Int8,
            }]
        }
        _ => return Err(unsupported()),
    };
    label_derived(&mut columns, &alias, labels)?;
    Ok(SourcePlan { kind, columns })
}

impl Plan<'_> {
    pub(super) fn expand(
        &self,
        inputs: Vec<Vec<Value>>,
        parameters: &[Value],
        context: EvaluationContext,
    ) -> Result<Vec<Vec<Value>>> {
        let mut results = Vec::new();
        let mut bytes = 0;
        let candidates = match &self.input {
            SourceKind::Table(t, _) => t.rows.len(),
            SourceKind::Inherited(parts) => parts.iter().map(|p| p.table.rows.len()).sum(),
            _ => unreachable!(),
        };
        if candidates.saturating_mul(inputs.len()) > MAX_TABLE_ROWS {
            return Err(limit("lateral sample candidate limit exceeded"));
        }
        let seed = self.seed()?;
        for input in inputs {
            context.check_timeout()?;
            let mut rows = self.scan(&input, parameters, context, seed)?;
            if self.projection == Projection::LateralCount {
                rows = vec![vec![Value::Integer(rows.len() as i64)]];
            }
            if results.len() + rows.len() > MAX_ROWS {
                return Err(limit("cross join row limit exceeded"));
            }
            for row in rows {
                bytes = write::budget(bytes, input.iter().chain(&row).map(Value::bytes).sum())?;
                let mut result = input.clone();
                result.extend(row);
                results.push(result);
            }
        }
        Ok(results)
    }
}
