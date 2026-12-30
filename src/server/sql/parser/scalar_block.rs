//! Bounded void routines with local slots. Bind every branch at definition
//! time, but evaluate only the selected branches for each call.
use super::*;
use crate::sql::{
    bind::{self, Bound, Column},
    plpgsql::{MAX_BODY_BYTES, MAX_DEPTH, MAX_STATEMENTS},
    routines::{self, Registry, Signature},
};

#[derive(Clone, Debug)]
pub(in crate::sql) struct Block {
    slots: usize,
    steps: Vec<Step>,
}

#[derive(Clone, Debug)]
enum Step {
    Assign(usize, Box<Bound>),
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
) -> Result<Option<Block>> {
    let mut p = statement_parser(body, enums, crate::sql::SearchPath::Public)?;
    if !p.eat("declare") {
        return Ok(None);
    }
    let mut columns = Vec::new();
    for (name, ty) in &sig.args {
        let name = name.clone().ok_or_else(unsupported)?;
        columns.push(Column {
            qualifier: None,
            name,
            ty: *ty,
        });
    }
    while !p.eat("begin") {
        if columns.len() >= 128 {
            return Err(unsupported());
        }
        let name = p.identifier()?;
        if columns.iter().any(|c| c.name == name) {
            return Err(unsupported());
        }
        let ty = p.datatype()?;
        if !matches!(
            ty,
            Type::Bool | Type::Text | Type::Int4 | Type::Int8 | Type::Bytea | Type::Array(_)
        ) {
            return Err(unsupported());
        }
        p.expect(";")?;
        columns.push(Column {
            qualifier: None,
            name,
            ty,
        });
    }
    let slots = columns.len();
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
    let steps = scope.statements(&mut p, 0)?;
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(unsupported());
    }
    Ok(Some(Block { slots, steps }))
}

impl Scope<'_> {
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
        while !p.is("end") && !p.is("else") && !p.is("elsif") {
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
                let expr = self.expression(p)?;
                let ty = self.columns[slot].ty;
                if !routines::implicit(expr.ty, ty) {
                    return Err(unsupported());
                }
                Step::Assign(slot, Box::new(bind::coerce(expr, ty)?))
            };
            p.expect(";")?;
            steps.push(step);
        }
        Ok(steps)
    }
}

impl Block {
    pub(in crate::sql) fn execute(&self, args: &[Value], context: EvaluationContext) -> Result<()> {
        let mut slots = args.to_vec();
        slots.resize(self.slots, Value::Null);
        execute(&self.steps, &mut slots, args, context)
    }
}

fn execute(
    steps: &[Step],
    slots: &mut [Value],
    args: &[Value],
    context: EvaluationContext,
) -> Result<()> {
    for step in steps {
        context.check_timeout()?;
        match step {
            Step::Assign(i, expr) => {
                slots[*i] = bind::evaluate(expr, slots, args, context)?;
                if slots.iter().map(Value::bytes).sum::<usize>() > 32 * 1024 * 1024 {
                    return Err(SqlError::new("54000", "routine variable limit exceeded"));
                }
            }
            Step::If(cases, other) => {
                let mut selected = other;
                for (test, branch) in cases {
                    if bind::evaluate(test, slots, args, context)? == Value::Bool(true) {
                        selected = branch;
                        break;
                    }
                }
                execute(selected, slots, args, context)?;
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
    }
    Ok(())
}
