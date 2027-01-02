//! Bounded scalar routines with local slots. Bind every branch at definition
//! time, but evaluate only the selected branches for each call.
use super::*;
use crate::sql::{
    bind::{self, Bound, Column},
    plpgsql::{MAX_BODY_BYTES, MAX_DEPTH, MAX_STATEMENTS},
    routines::{self, Registry, Signature},
};

#[derive(Clone, Debug)]
pub(in crate::sql) struct Block {
    columns: Vec<Column>,
    steps: Vec<Step>,
}

#[derive(Clone, Debug)]
enum Step {
    Assign(usize, Box<Bound>),
    Query {
        slot: usize,
        visible: usize,
        query: Box<Select>,
    },
    If(Vec<(Bound, Vec<Step>)>, Vec<Step>),
    Notice(String, Vec<Bound>),
}

struct Scope<'a> {
    columns: Vec<Column>,
    params: Vec<Type>,
    context: BindingContext<'a>,
    count: usize,
}

fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported scalar block statement or expression")
}

pub(in crate::sql) fn compile(
    body: &str,
    sig: &Signature,
    registry: &Registry,
    enums: Option<&crate::sql::enums::Registry>,
) -> Result<Option<(Block, Bound)>> {
    let mut p = statement_parser(body, enums, crate::sql::SearchPath::Public)?;
    if !p.eat("declare") {
        return Ok(None);
    }
    // Keep procedural EXECUTE INTO on the separate exception-handler path.
    if sig.result != Type::Void
        && p.tokens
            .iter()
            .any(|t| matches!(&t.kind,TokenKind::Word(w) if w=="execute"))
    {
        return Ok(None);
    }
    let mut columns = Vec::new();
    for (name, ty) in &sig.args {
        let name = name.clone().unwrap_or_default();
        columns.push(Column {
            qualifier: None,
            name,
            ty: *ty,
        });
    }
    let mut scope = Scope {
        columns,
        params: sig.types(),
        context: BindingContext {
            routines: Some(registry),
            enums,
            ..Default::default()
        },
        count: 0,
    };
    let mut steps = Vec::new();
    while !p.eat("begin") {
        if scope.columns.len() >= 128 {
            return Err(unsupported());
        }
        let name = p.identifier()?;
        if scope.columns.iter().any(|c| c.name == name) {
            return Err(unsupported());
        }
        let ty = p.datatype()?;
        if !matches!(
            ty,
            Type::Bool
                | Type::Text
                | Type::Int2
                | Type::Int4
                | Type::Int8
                | Type::Float4
                | Type::Float8
                | Type::Numeric
                | Type::Bytea
                | Type::Array(_)
        ) {
            // The single-assignment compiler also supports domain and range
            // locals. It checks the full body and emits the declared cast.
            if sig.result != Type::Void {
                return Ok(None);
            }
            return Err(unsupported());
        }
        let slot = scope.columns.len();
        scope.columns.push(Column {
            qualifier: None,
            name,
            ty,
        });
        if !p.is(";") {
            scope.charge()?;
            if !p.eat("default") {
                p.eat(":");
                p.expect("=")?;
            }
            steps.push(scope.assignment(&mut p, slot)?);
        }
        p.expect(";")?;
    }
    steps.extend(scope.statements(&mut p, 0)?);
    let value = if sig.result == Type::Void {
        Bound {
            ty: Type::Void,
            kind: bind::Kind::Literal(Value::Text(String::new())),
            label: String::new(),
        }
    } else {
        p.expect("return")?;
        // Scalar RETURN expressions can only see parameters and locals.
        // A free column would require SQL execution outside this scope.
        let expr = scope.expression(&mut p).map_err(|error| {
            if error.code == "42703" {
                unsupported()
            } else {
                error
            }
        })?;
        p.expect(";")?;
        assignment_cast(expr, sig.result)?
    };
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(unsupported());
    }
    Ok(Some((
        Block {
            columns: scope.columns,
            steps,
        },
        value,
    )))
}

fn assignable(from: Type, to: Type) -> bool {
    routines::implicit(from, to)
        || matches!(
            (from.numeric_base(), to),
            (
                Type::Numeric | Type::Int2 | Type::Int4 | Type::Int8 | Type::Float4,
                Type::Float8
            )
        )
}
fn assignment_cast(expr: Bound, target: Type) -> Result<Bound> {
    if !assignable(expr.ty, target) {
        return Err(unsupported());
    }
    bind::coerce(expr, target)
}

fn read_only(query: &Select) -> Result<()> {
    // These blocks have no database snapshot. Use only generated inputs,
    // including chained CTEs lowered by the parser to derived scans.
    if !query.memberships.is_empty() || !query.unions.is_empty() {
        return Err(unsupported());
    }
    for source in &query.sources {
        match source {
            Source::Series(..) => (),
            Source::Derived(inner, _, DerivedMode::Table, _) => read_only(inner)?,
            _ => return Err(unsupported()),
        }
    }
    Ok(())
}

fn prepare<'a>(
    query: &Select,
    columns: &[Column],
    catalog: &'a crate::sql::engine::Catalog,
    context: BindingContext,
) -> Result<crate::sql::engine::PreparedSelect<'a>> {
    let types = columns.iter().map(|c| c.ty).collect::<Vec<_>>();
    crate::sql::engine::prepare_select_with_parameters_with_context(
        query.clone(),
        catalog,
        &types,
        BindingContext {
            local_variables: columns,
            ..context
        },
    )
}

impl Scope<'_> {
    fn assignment(&self, p: &mut Parser<'_>, slot: usize) -> Result<Step> {
        let ty = self.columns[slot].ty;
        if p.is("(")
            && matches!(p.tokens.get(p.cursor+1).map(|t|&t.kind),Some(TokenKind::Word(w)) if w=="select" || w=="with")
        {
            p.expect("(")?;
            let start = p.cursor;
            let query = if p.eat("with") {
                let Statement::Select(select) = p.nonrecursive_ctes()? else {
                    return Err(p.fail("expected read-only WITH query"));
                };
                select
            } else {
                p.expect("select")?;
                p.nested_select()?
            };
            if p.tokens[start..p.cursor]
                .iter()
                .any(|t| matches!(t.kind,TokenKind::Parameter(n) if n>self.params.len()))
            {
                return Err(unsupported());
            }
            p.expect(")")?;
            read_only(&query)?;
            let catalog = crate::sql::engine::Catalog::default();
            let fields = prepare(&query, &self.columns, &catalog, self.context)?.describe();
            let [field] = fields.as_slice() else {
                return Err(SqlError::new(
                    "42601",
                    "subquery must return only one column",
                ));
            };
            if !assignable(field.ty, ty) {
                return Err(unsupported());
            }
            return Ok(Step::Query {
                slot,
                visible: self.columns.len(),
                query: Box::new(query),
            });
        }
        Ok(Step::Assign(
            slot,
            Box::new(assignment_cast(self.expression(p)?, ty)?),
        ))
    }

    fn expression(&self, p: &mut Parser<'_>) -> Result<Bound> {
        let mut row = vec![p.expr(0)?];
        crate::sql::parameters::resolve_rows(std::slice::from_mut(&mut row), &self.params)?;
        let expr = bind::bind_with_context(&row[0], &self.columns, self.context)?;
        if !routines::scalar(&expr) {
            return Err(unsupported());
        }
        Ok(expr)
    }
    fn charge(&mut self) -> Result<()> {
        self.count += 1;
        if self.count > MAX_STATEMENTS {
            return Err(SqlError::new(
                "54000",
                "function body statement limit exceeded",
            ));
        }
        Ok(())
    }
    fn statements(&mut self, p: &mut Parser<'_>, depth: usize) -> Result<Vec<Step>> {
        if depth > MAX_DEPTH {
            return Err(SqlError::new(
                "54000",
                "function body nesting limit exceeded",
            ));
        }
        let mut steps = Vec::new();
        while !p.is("end") && !p.is("else") && !p.is("elsif") && !p.is("return") {
            self.charge()?;
            let step = if p.eat("if") {
                let mut cases = Vec::new();
                loop {
                    let cond = bind::boolean_expr(self.expression(p)?)?;
                    p.expect("then")?;
                    cases.push((cond, self.statements(p, depth + 1)?));
                    if !p.eat("elsif") {
                        break;
                    }
                    self.charge()?;
                }
                let other = if p.eat("else") {
                    self.statements(p, depth + 1)?
                } else {
                    vec![]
                };
                p.expect("end")?;
                p.expect("if")?;
                Step::If(cases, other)
            } else if p.eat("raise") {
                p.expect("notice")?;
                let fmt = p.string_literal()?;
                let mut args = vec![];
                while p.eat(",") {
                    self.charge()?;
                    args.push(self.expression(p)?);
                }
                if fmt.replace("%%", "").matches('%').count() != args.len() {
                    return Err(unsupported());
                }
                Step::Notice(fmt, args)
            } else {
                let name = p.identifier()?;
                let slot = self
                    .columns
                    .iter()
                    .position(|c| c.name == name)
                    .filter(|&i| i >= self.params.len())
                    .ok_or_else(unsupported)?;
                p.eat(":");
                p.expect("=")?;
                self.assignment(p, slot)?
            };
            p.expect(";")?;
            steps.push(step);
        }
        Ok(steps)
    }
}

impl Block {
    pub(in crate::sql) fn execute(
        &self,
        args: &[Value],
        context: EvaluationContext,
    ) -> Result<Vec<Value>> {
        let mut slots = args.to_vec();
        slots.resize(self.columns.len(), Value::Null);
        execute(&self.steps, &self.columns, &mut slots, args, context)?;
        Ok(slots)
    }
}

fn execute(
    steps: &[Step],
    columns: &[Column],
    slots: &mut [Value],
    args: &[Value],
    context: EvaluationContext,
) -> Result<()> {
    for step in steps {
        context.check_timeout()?;
        match step {
            Step::Assign(i, expr) => {
                slots[*i] = bind::evaluate(expr, slots, args, context)?;
            }
            Step::Query {
                slot,
                visible,
                query,
            } => {
                let catalog = crate::sql::engine::Catalog::default();
                let plan = prepare(query, &columns[..*visible], &catalog, context.into())?;
                let mut output = plan.execute_with_context(&slots[..*visible], context)?;
                slots[*slot] = match output.rows.as_mut_slice() {
                    [] => Value::Null,
                    [row] => cast_context(
                        row.pop().ok_or_else(unsupported)?,
                        output.columns[0].ty,
                        columns[*slot].ty,
                        false,
                        context,
                    )?,
                    _ => {
                        return Err(SqlError::new(
                            "21000",
                            "more than one row returned by a subquery used as an expression",
                        ));
                    }
                };
            }
            Step::If(cases, other) => {
                let mut selected = other;
                for (test, branch) in cases {
                    if bind::evaluate(test, slots, args, context)? == Value::Bool(true) {
                        selected = branch;
                        break;
                    }
                }
                execute(selected, columns, slots, args, context)?;
            }
            Step::Notice(fmt, expressions) => {
                let mut text = String::new();
                let mut chars = fmt.chars().peekable();
                let mut expressions = expressions.iter();
                while let Some(c) = chars.next() {
                    if c != '%' || chars.next_if_eq(&'%').is_some() {
                        text.push(c);
                    } else {
                        let value = bind::evaluate(
                            expressions.next().expect("checked format"),
                            slots,
                            args,
                            context,
                        )?;
                        text.push_str(
                            value
                                .wire_with_context(context)
                                .as_deref()
                                .unwrap_or("<NULL>"),
                        );
                    }
                    if text.len() > MAX_BODY_BYTES {
                        return Err(SqlError::new(
                            "54000",
                            "invalid or oversized routine notice",
                        ));
                    }
                }
                if text.contains('\0') {
                    return Err(unsupported());
                }
                context.txid.ok_or_else(unsupported)?.notice(&text)?;
            }
        }
        if slots.iter().map(Value::bytes).sum::<usize>() > 32 * 1024 * 1024 {
            return Err(SqlError::new("54000", "routine variable limit exceeded"));
        }
    }
    Ok(())
}
