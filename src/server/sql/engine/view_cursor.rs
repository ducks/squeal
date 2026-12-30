use super::*;

pub(super) fn contains_view(source: &SourcePlan<'_>) -> bool {
    match &source.kind {
        SourceKind::View(_) => true,
        SourceKind::Join(a, b, ..) => contains_view(a) || contains_view(b),
        _ => false,
    }
}

pub(super) fn scan<'a>(
    plans: &'a [SourcePlan<'a>],
    parameters: &'a [Value],
    context: EvaluationContext<'a>,
    visit: &mut dyn FnMut(&[Value]) -> Result<bool>,
) -> Result<()> {
    let mut cursor = Cursor::plans(plans, parameters, context)?;
    while let Some(row) = cursor.next()? {
        if !visit(&row)? {
            break;
        }
    }
    Ok(())
}

enum Cursor<'a> {
    Rows {
        rows: Cow<'a, [Vec<Value>]>,
        position: usize,
    },
    Function {
        plan: &'a SourcePlan<'a>,
        parameters: &'a [Value],
        context: Box<EvaluationContext<'a>>,
        rows: Option<Result<Vec<Vec<Value>>>>,
        position: usize,
    },
    View(Box<ViewCursor<'a>>),
    Join(Box<JoinCursor<'a>>),
    Product(Box<ProductCursor<'a>>),
}

impl<'a> Cursor<'a> {
    fn plans(
        plans: &'a [SourcePlan<'a>],
        parameters: &'a [Value],
        context: EvaluationContext<'a>,
    ) -> Result<Self> {
        if !plans.iter().any(contains_view) {
            return Ok(Self::Rows {
                rows: scan_rows(plans, parameters, context)?,
                position: 0,
            });
        }
        if let [source] = plans {
            return Self::source(source, 0, parameters, context);
        }
        let sources = plans
            .iter()
            .map(|source| Self::source(source, 0, parameters, context))
            .collect::<Result<Vec<_>>>()?;
        let rows = vec![Vec::new(); sources.len()];
        Ok(Self::Product(Box::new(ProductCursor {
            sources,
            rows,
            level: 0,
            finished: false,
            budget: Budget::default(),
        })))
    }

    fn source(
        plan: &'a SourcePlan<'a>,
        depth: usize,
        parameters: &'a [Value],
        context: EvaluationContext<'a>,
    ) -> Result<Self> {
        if depth > 64 {
            return Err(limit("join nesting limit exceeded"));
        }
        Ok(match &plan.kind {
            SourceKind::Table(table, _) => Self::Rows {
                rows: Cow::Borrowed(&table.rows),
                position: 0,
            },
            SourceKind::Heap(..)
            | SourceKind::FullUsing(..)
            | SourceKind::Sample(..)
            | SourceKind::Inherited(..)
            | SourceKind::NumaAllocations
            | SourceKind::Series(_)
            | SourceKind::LateralValues(_)
            | SourceKind::LateralSeries(_)
            | SourceKind::PartitionLookup(..)
            | SourceKind::TableFunction(_)
            | SourceKind::Working
            | SourceKind::Recursive(_)
            | SourceKind::Derived(..) => Self::Function {
                plan,
                parameters,
                context: Box::new(context),
                rows: None,
                position: 0,
            },
            SourceKind::View(plan) => Self::View(Box::new(ViewCursor {
                plan,
                parameters,
                context,
                input: None,
                rows: Vec::new(),
                position: 0,
                bytes: 0,
                finished: false,
                failure: None,
            })),
            SourceKind::Join(_, _, _, super::super::parser::JoinType::Full) => Self::Function {
                plan,
                parameters,
                context: Box::new(context),
                rows: None,
                position: 0,
            },
            SourceKind::Join(left, right, on, kind) => {
                let nullable = matches!(kind, super::super::parser::JoinType::Left);
                Self::Join(Box::new(JoinCursor::new(
                    Self::source(left, depth + 1, parameters, context)?,
                    Self::source(right, depth + 1, parameters, context)?,
                    on,
                    nullable,
                    (left.columns.len(), right.columns.len()),
                    parameters,
                    context,
                )))
            }
        })
    }

    fn next(&mut self) -> Result<Option<Vec<Value>>> {
        match self {
            Self::Rows { rows, position } => {
                let row = rows.get(*position).cloned();
                *position += usize::from(row.is_some());
                Ok(row)
            }
            Self::Function {
                plan,
                parameters,
                context,
                rows,
                position,
            } => {
                let rows = rows.get_or_insert_with(|| source_rows(plan, 0, parameters, **context));
                let row = rows.as_ref().map_err(Clone::clone)?.get(*position).cloned();
                *position += usize::from(row.is_some());
                Ok(row)
            }
            Self::View(view) => view.next(),
            Self::Join(join) => join.next(),
            Self::Product(product) => product.next(),
        }
    }

    fn rewind(&mut self) {
        // Rewinding preserves cached values and already-charged candidate work.
        match self {
            Self::Rows { position, .. } | Self::Function { position, .. } => *position = 0,
            Self::View(view) => view.position = 0,
            Self::Join(join) => {
                join.left.rewind();
                join.right.rewind();
                join.current = None;
                join.match_position = 0;
            }
            Self::Product(product) => {
                product.level = 0;
                product.finished = false;
                for source in &mut product.sources {
                    source.rewind();
                }
            }
        }
    }
}

struct ProductCursor<'a> {
    sources: Vec<Cursor<'a>>,
    rows: Vec<Vec<Value>>,
    level: usize,
    finished: bool,
    budget: Budget,
}

impl ProductCursor<'_> {
    fn next(&mut self) -> Result<Option<Vec<Value>>> {
        if self.finished {
            return Ok(None);
        }
        loop {
            if let Some(row) = self.sources[self.level].next()? {
                self.rows[self.level] = row;
                let combined = self.rows[..=self.level]
                    .iter()
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>();
                self.budget.charge(&combined)?;
                if self.level + 1 == self.sources.len() {
                    return Ok(Some(combined));
                }
                self.level += 1;
                self.sources[self.level].rewind();
            } else if self.level == 0 {
                self.finished = true;
                return Ok(None);
            } else {
                self.level -= 1;
            }
        }
    }
}

struct ViewCursor<'a> {
    plan: &'a PreparedSelect<'a>,
    parameters: &'a [Value],
    context: EvaluationContext<'a>,
    input: Option<Selection<'a>>,
    rows: Vec<Vec<Value>>,
    position: usize,
    bytes: usize,
    finished: bool,
    failure: Option<SqlError>,
}

impl ViewCursor<'_> {
    fn next(&mut self) -> Result<Option<Vec<Value>>> {
        // A retained error follows the cached rows, including after a rewind.
        if let Some(row) = self.rows.get(self.position) {
            self.position += 1;
            return Ok(Some(row.clone()));
        }
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if self.finished {
            return Ok(None);
        }
        let result = (|| {
            if self.input.is_none() {
                self.input = Some(Selection::open(self.plan, self.parameters, self.context)?);
            }
            let Some(row) = self.input.as_mut().unwrap().next()? else {
                return Ok(None);
            };
            self.bytes = self
                .bytes
                .checked_add(row.iter().map(Value::bytes).sum())
                .filter(|bytes| *bytes <= MAX_BYTES)
                .ok_or_else(|| limit("view replay memory limit exceeded"))?;
            if self.rows.len() >= MAX_ROWS {
                return Err(limit("view replay row limit exceeded"));
            }
            self.rows.push(row.clone());
            self.position += 1;
            Ok(Some(row))
        })();
        match &result {
            Ok(None) => self.finished = true,
            Err(error) => self.failure = Some(error.clone()),
            _ => {}
        }
        result
    }
}

enum Selection<'a> {
    Buffered(Box<materialized_select::Rows<'a>>),
    Streaming {
        plan: &'a PreparedSelect<'a>,
        input: Option<Box<Cursor<'a>>>,
        parameters: &'a [Value],
        context: Box<EvaluationContext<'a>>,
        offset: u64,
        count: Option<u64>,
        seen: u64,
        bytes: usize,
        done: bool,
    },
}

impl<'a> Selection<'a> {
    fn open(
        plan: &'a PreparedSelect<'a>,
        parameters: &'a [Value],
        context: EvaluationContext<'a>,
    ) -> Result<Self> {
        super::super::parameters::validate(plan.parameter_types(), parameters)?;
        if plan.distinct
            || plan.having.is_some()
            || !plan.group_by.is_empty()
            || !plan.order.is_empty()
        {
            return Ok(Self::Buffered(Box::new(
                plan.materialized_rows(parameters, context)?,
            )));
        }
        let relations = context.relations.unwrap_or(&plan.relations);
        let context = context.with_relations(relations);
        let offset = page_count(plan.offset.as_ref(), "OFFSET", parameters, context)?.unwrap_or(0);
        let count = page_count(plan.count.as_ref(), "LIMIT", parameters, context)?;
        if relations.bytes() > MAX_BYTES {
            return Err(limit("query relation-name memory limit exceeded"));
        }
        Ok(Self::Streaming {
            plan,
            input: None,
            parameters,
            context: Box::new(context),
            offset,
            count,
            seen: 0,
            bytes: relations.bytes(),
            done: count == Some(0),
        })
    }

    fn next(&mut self) -> Result<Option<Vec<Value>>> {
        match self {
            Self::Buffered(rows) => rows.next(),
            Self::Streaming {
                plan,
                input,
                parameters,
                context,
                offset,
                count,
                seen,
                bytes,
                done,
            } => {
                if *done {
                    return Ok(None);
                }
                if input.is_none() {
                    *input = Some(Box::new(Cursor::plans(&plan.plans, parameters, **context)?));
                }
                loop {
                    let Some(row) = input.as_mut().unwrap().next()? else {
                        *done = true;
                        return Ok(None);
                    };
                    if let Some(filter) = &plan.filter {
                        if bind::evaluate(filter, &row, parameters, **context)? != Value::Bool(true)
                        {
                            continue;
                        }
                    }
                    let projection_context = context.with_row_number(*seen);
                    let mut projected = Vec::with_capacity(plan.projections.len());
                    for expression in &plan.projections {
                        let value =
                            bind::evaluate(expression, &row, parameters, projection_context)?;
                        *bytes = bytes
                            .checked_add(value.bytes())
                            .filter(|bytes| *bytes <= MAX_BYTES)
                            .ok_or_else(|| limit("query result memory limit exceeded"))?;
                        projected.push(value);
                    }
                    *seen += 1;
                    *done = count.is_some_and(|count| *seen >= offset.saturating_add(count));
                    if *seen > *offset {
                        return Ok(Some(projected));
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct Budget {
    rows: usize,
    bytes: usize,
}
impl Budget {
    fn charge(&mut self, row: &[Value]) -> Result<()> {
        self.rows += 1;
        self.bytes = self
            .bytes
            .checked_add(row.iter().map(Value::bytes).sum())
            .filter(|bytes| *bytes <= MAX_BYTES)
            .ok_or_else(|| limit("cross join memory limit exceeded"))?;
        if self.rows > MAX_ROWS {
            return Err(limit("cross join row limit exceeded"));
        }
        Ok(())
    }
}

struct JoinCursor<'a> {
    left: Cursor<'a>,
    right: Cursor<'a>,
    on: &'a Bound,
    nullable: bool,
    right_width: usize,
    parameters: &'a [Value],
    context: EvaluationContext<'a>,
    current: Option<Vec<Value>>,
    matched: bool,
    keys: Option<(usize, usize)>,
    index: Option<BTreeMap<Value, Vec<Vec<Value>>>>,
    match_position: usize,
    budget: Budget,
}

impl<'a> JoinCursor<'a> {
    fn new(
        left: Cursor<'a>,
        right: Cursor<'a>,
        on: &'a Bound,
        nullable: bool,
        widths: (usize, usize),
        parameters: &'a [Value],
        context: EvaluationContext<'a>,
    ) -> Self {
        let (left_width, right_width) = widths;
        let keys = if nullable {
            None
        } else {
            equality_keys(on, left_width)
        };
        Self {
            left,
            right,
            on,
            nullable,
            right_width,
            parameters,
            context,
            current: None,
            matched: false,
            keys,
            index: None,
            match_position: 0,
            budget: Budget::default(),
        }
    }

    fn next(&mut self) -> Result<Option<Vec<Value>>> {
        loop {
            if self.current.is_none() {
                self.current = self.left.next()?;
                if self.current.is_none() {
                    return Ok(None);
                }
                self.matched = false;
                self.match_position = 0;
                self.right.rewind();
            }
            let left = self.current.as_ref().unwrap();
            if let Some((left_key, right_key)) = self.keys {
                if self.index.is_none() {
                    let mut index = BTreeMap::<Value, Vec<Vec<Value>>>::new();
                    let mut budget = Budget::default();
                    while let Some(row) = self.right.next()? {
                        budget.charge(&row)?;
                        let key = &row[right_key];
                        if *key != Value::Null {
                            budget.bytes = budget
                                .bytes
                                .checked_add(key.bytes() + 96)
                                .filter(|bytes| *bytes <= MAX_BYTES)
                                .ok_or_else(|| limit("equality join memory limit exceeded"))?;
                            index.entry(key.clone()).or_default().push(row);
                        }
                    }
                    self.index = Some(index);
                }
                if left[left_key] != Value::Null {
                    if let Some(right) = self
                        .index
                        .as_ref()
                        .unwrap()
                        .get(&left[left_key])
                        .and_then(|rows| rows.get(self.match_position))
                    {
                        self.match_position += 1;
                        let mut row = left.clone();
                        row.extend_from_slice(right);
                        self.budget.charge(&row)?;
                        if bind::evaluate(self.on, &row, self.parameters, self.context)?
                            != Value::Bool(true)
                        {
                            continue;
                        }
                        return Ok(Some(row));
                    }
                }
                self.current = None;
                continue;
            }
            let impossible = matches!(
                self.on.kind,
                Kind::Literal(Value::Bool(false) | Value::Null)
            );
            if !impossible {
                if let Some(right) = self.right.next()? {
                    let mut row = left.clone();
                    row.extend(right);
                    self.budget.charge(&row)?;
                    if bind::evaluate(self.on, &row, self.parameters, self.context)?
                        == Value::Bool(true)
                    {
                        self.matched = true;
                        return Ok(Some(row));
                    }
                    continue;
                }
            }
            if self.nullable && !self.matched {
                let mut row = self.current.take().unwrap();
                row.extend(std::iter::repeat_n(Value::Null, self.right_width));
                self.budget.charge(&row)?;
                return Ok(Some(row));
            }
            self.current = None;
        }
    }
}

fn equality_keys(on: &Bound, width: usize) -> Option<(usize, usize)> {
    let Kind::Binary(op, a, b) = &on.kind else {
        return None;
    };
    if op == "and" {
        // Probe one integer key and recheck the full predicate for each candidate.
        if let Some((JoinProbe::Direct(left), right)) = super::equality_keys(on, width) {
            return Some((left.0, right.0));
        }
    }
    if op != "=" || a.ty != b.ty {
        return None;
    }
    let (Kind::Column(a), Kind::Column(b)) = (&a.kind, &b.kind) else {
        return None;
    };
    if *a < width && *b >= width {
        Some((*a, *b - width))
    } else if *b < width && *a >= width {
        Some((*b, *a - width))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{parser, run};

    #[test]
    fn wide_source_lists_use_bounded_iterative_products() {
        let mut catalog = Catalog::default();
        run(
            "CREATE VIEW token_view AS SELECT gen_random_uuid() AS token",
            &mut catalog,
        )
        .unwrap();
        let sources = (0..96)
            .map(|index| format!("token_view v{index}"))
            .collect::<Vec<_>>()
            .join(",");
        let output = run(
            &format!("SELECT v0.token=v0.token FROM {sources}"),
            &mut catalog,
        )
        .unwrap();
        assert_eq!(output.rows, [vec![Value::Bool(true)]]);
    }

    #[test]
    fn replay_preserves_values_and_resumes_before_a_later_error() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE inputs (id int)", &mut catalog).unwrap();
        run("INSERT INTO inputs VALUES (1),(2),(3)", &mut catalog).unwrap();
        run("CREATE VIEW volatile_rows AS SELECT id,gen_random_uuid() AS token,(CASE WHEN id=3 THEN 'bad' ELSE '10' END)::int AS value FROM inputs", &mut catalog).unwrap();
        let Statement::Select(query) = parser::parse("SELECT * FROM volatile_rows").unwrap() else {
            panic!()
        };
        let plan = prepare_select(query, &catalog).unwrap();
        let context = EvaluationContext::default().with_relations(&plan.relations);
        let mut cursor = Cursor::plans(&plan.plans, &[], context).unwrap();
        let first = cursor.next().unwrap().unwrap();
        assert_eq!(first[0], Value::Integer(1));
        assert!(matches!(first[1], Value::Uuid(_)));
        cursor.rewind();
        assert_eq!(cursor.next().unwrap().unwrap(), first);
        let second = cursor.next().unwrap().unwrap();
        assert_eq!(second[0], Value::Integer(2));
        cursor.rewind();
        assert_eq!(cursor.next().unwrap().unwrap(), first);
        assert_eq!(cursor.next().unwrap().unwrap(), second);
        let error = cursor.next().unwrap_err();
        assert_eq!(error.code, "22P02");
        cursor.rewind();
        assert_eq!(cursor.next().unwrap().unwrap(), first);
        assert_eq!(cursor.next().unwrap().unwrap(), second);
        assert_eq!(cursor.next().unwrap_err(), error);
        let mut fresh = Cursor::plans(&plan.plans, &[], context).unwrap();
        assert_ne!(fresh.next().unwrap().unwrap()[1], first[1]);
    }
}
