//! Read-only anonymous blocks with record and integer loop variables.
//! Record field types are known only after planning each query, especially
//! EXECUTE. Bind local expressions against the current row descriptor.
use super::*;
use crate::sql::{
    Catalog, engine, record, settings::SettingsCommand, settings_state::SettingsState,
};

pub(in crate::sql) struct Program {
    locals: Vec<Column>,
    body: Vec<Action>,
    handler: Option<(&'static str, Vec<Action>)>,
}

enum Severity {
    Info,
    Notice,
    Warning,
}
enum Action {
    Assign(String, Box<Expr>),
    Into(String, Box<Expr>),
    SelectInto(String, Box<Select>),
    Perform(Box<Expr>),
    Set(SettingsCommand),
    If(Box<Expr>, Vec<Action>, Vec<Action>),
    Raise(Severity, String, Vec<Expr>),
    For(String, Source, Vec<Action>),
}
enum Source {
    Query(Box<Select>),
    Dynamic(Box<Expr>),
    Range(Box<Expr>, Box<Expr>),
}

pub(super) fn compile(p: &mut Parser<'_>, locals: Vec<Column>) -> Result<Program> {
    p.expect("begin")?;
    let mut budget = MAX_STATEMENTS;
    let body = actions(p, 0, &mut budget)?;
    let handler = if p.eat("exception") {
        p.expect("when")?;
        let code = super::loops::condition(&p.identifier()?)?;
        p.expect("then")?;
        Some((code, actions(p, 0, &mut budget)?))
    } else {
        None
    };
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(p.fail("unexpected syntax after anonymous block"));
    }
    Ok(Program {
        locals,
        body,
        handler,
    })
}

fn actions(p: &mut Parser<'_>, depth: usize, budget: &mut usize) -> Result<Vec<Action>> {
    if depth > 8 {
        return Err(SqlError::new(
            "54000",
            "anonymous control nesting limit exceeded",
        ));
    }
    let mut result = vec![];
    while !p.is("end") && !p.is("else") && !p.is("exception") {
        *budget = budget
            .checked_sub(1)
            .ok_or_else(|| SqlError::new("54000", "too many block statements"))?;
        let action = if p.eat("for") {
            let variable = p.identifier()?;
            p.expect("in")?;
            let source = if p.eat("select") {
                // LOOP is a permitted implicit alias in plain SQL.
                let end = p.tokens[p.cursor..]
                    .iter()
                    .position(|t| matches!(&t.kind,TokenKind::Word(w) if w=="loop"))
                    .ok_or_else(|| p.fail("expected LOOP"))?;
                let tail = p.tokens.split_off(p.cursor + end);
                let query = p.nested_select()?;
                if p.cursor != p.tokens.len() {
                    return Err(p.fail("unexpected syntax before LOOP"));
                }
                p.tokens.extend(tail);
                Source::Query(Box::new(query))
            } else if p.eat("execute") {
                Source::Dynamic(Box::new(p.expr(0)?))
            } else {
                let first = p.expr(0)?;
                p.expect("..")?;
                Source::Range(Box::new(first), Box::new(p.expr(0)?))
            };
            p.expect("loop")?;
            let body = actions(p, depth + 1, budget)?;
            p.expect("end")?;
            p.expect("loop")?;
            Action::For(variable, source, body)
        } else if p.eat("if") {
            let test = p.expr(0)?;
            p.expect("then")?;
            let yes = actions(p, depth + 1, budget)?;
            let no = if p.eat("else") {
                actions(p, depth + 1, budget)?
            } else {
                vec![]
            };
            p.expect("end")?;
            p.expect("if")?;
            Action::If(Box::new(test), yes, no)
        } else if p.is("set") {
            let Statement::Setting(command) = p.statement()? else {
                return Err(p.fail("expected SET"));
            };
            if !matches!(&command, SettingsCommand::Set { name, .. } if matches!(name.as_str(), "enable_seqscan" | "enable_bitmapscan"))
            {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported planner setting in anonymous block",
                ));
            }
            Action::Set(command)
        } else if p.eat("perform") {
            Action::Perform(Box::new(p.expr(0)?))
        } else if p.eat("select") {
            let start = p.cursor;
            // Parse one scalar target before removing the PL/pgSQL INTO clause.
            p.expr(0)?;
            let into = p.cursor;
            p.expect("into")?;
            let target = p.identifier()?;
            p.tokens.drain(into..p.cursor);
            p.cursor = start;
            Action::SelectInto(target, Box::new(p.nested_select()?))
        } else if p.eat("execute") {
            let command = Box::new(p.expr(0)?);
            p.expect("into")?;
            Action::Into(p.identifier()?, command)
        } else if p.eat("raise") {
            let severity = if p.eat("warning") {
                Severity::Warning
            } else if p.eat("info") {
                Severity::Info
            } else {
                p.expect("notice")?;
                Severity::Notice
            };
            let format = string(p)?;
            let mut args = vec![];
            while p.eat(",") {
                if args.len() == 64 {
                    return Err(SqlError::new("54000", "too many notice arguments"));
                }
                args.push(p.expr(0)?);
            }
            Action::Raise(severity, format, args)
        } else {
            let name = p.identifier()?;
            p.eat(":");
            p.expect("=")?;
            Action::Assign(name, Box::new(p.expr(0)?))
        };
        result.push(action);
        p.expect(";")?;
    }
    Ok(result)
}

impl Program {
    pub(super) fn run(
        &self,
        catalog: &mut Catalog,
        context: EvaluationContext,
        notices: &mut Vec<SqlError>,
        settings: &mut SettingsState,
        check: impl Fn(&mut Statement) -> Result<()>,
    ) -> Result<()> {
        let mut env = Runtime {
            catalog,
            settings,
            context,
            notices,
            check: &check,
            columns: self.locals.clone(),
            values: vec![Value::Null; self.locals.len()],
            steps: 32_768,
            bytes: 32 * 1024 * 1024,
        };
        if let Some((code, handler)) = &self.handler {
            let settings = env.settings.clone();
            if let Err(error) = env.execute(&self.body) {
                if error.code != *code {
                    return Err(error);
                }
                *env.settings = settings;
                env.context.scans = env.settings.evaluation_context().scans;
                env.columns.truncate(self.locals.len());
                env.values.truncate(self.locals.len());
                env.execute(handler)?;
            }
            Ok(())
        } else {
            env.execute(&self.body)
        }
    }
}

struct Runtime<'a> {
    catalog: &'a mut Catalog,
    settings: &'a mut SettingsState,
    context: EvaluationContext<'a>,
    notices: &'a mut Vec<SqlError>,
    check: &'a dyn Fn(&mut Statement) -> Result<()>,
    columns: Vec<Column>,
    values: Vec<Value>,
    steps: usize,
    bytes: usize,
}

impl Runtime<'_> {
    fn charge(&mut self, bytes: usize) -> Result<()> {
        self.context.check_timeout()?;
        self.steps = self
            .steps
            .checked_sub(1)
            .ok_or_else(|| SqlError::new("54000", "anonymous execution step limit exceeded"))?;
        self.bytes = self
            .bytes
            .checked_sub(bytes)
            .ok_or_else(|| SqlError::new("54000", "anonymous block memory limit exceeded"))?;
        Ok(())
    }
    fn eval(&self, expr: &Expr, target: Option<Type>) -> Result<Value> {
        let visible = self
            .columns
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.qualifier.is_none().then_some(i))
            .collect::<Vec<_>>();
        let bound = bind::bind_with_context(
            expr,
            &self.columns,
            BindingContext {
                visible_columns: Some(&visible),
                ..self.context.into()
            },
        )?;
        let value = match target {
            Some(ty) => bind::coerce(bound, ty)?,
            None => bound,
        };
        bind::evaluate(&value, &self.values, &[], self.context)
    }
    fn slot(&self, name: &str) -> Result<usize> {
        self.columns
            .iter()
            .position(|c| c.qualifier.is_none() && c.name == name)
            .ok_or_else(|| SqlError::new("42601", format!("\"{name}\" is not a known variable")))
    }
    fn integer(&self, expr: &Expr, bound: &str) -> Result<i32> {
        let Value::Integer(value) = self.eval(expr, Some(Type::Int4))? else {
            return Err(SqlError::new(
                "22004",
                format!("{bound} bound of FOR loop cannot be null"),
            ));
        };
        i32::try_from(value).map_err(|_| SqlError::new("22003", "integer out of range"))
    }
    fn dynamic(&mut self, expr: &Expr) -> Result<Statement> {
        let Value::Text(sql) = self.eval(expr, Some(Type::Text))? else {
            return Err(SqlError::new(
                "22004",
                "query string argument of EXECUTE is null",
            ));
        };
        self.charge(sql.len())?;
        parse_mode(&sql, self.context.enums, self.context.search_path, false)
    }

    fn query(&mut self, mut stmt: Statement) -> Result<crate::sql::Output> {
        if !matches!(stmt, Statement::Select(_) | Statement::Explain(..)) {
            return Err(SqlError::new(
                "0A000",
                "loop query requires SELECT or EXPLAIN SELECT",
            ));
        }
        (self.check)(&mut stmt)?;
        engine::execute_with_context(stmt, self.catalog, self.context)
    }

    fn scalar(&self, slot: usize, columns: &[Column]) -> Result<()> {
        if !matches!(columns, [column] if column.ty == self.columns[slot].ty) {
            return Err(SqlError::new(
                "0A000",
                "expected one matching scalar result column",
            ));
        }
        Ok(())
    }

    fn records(&mut self, name: &str, stmt: Statement, body: &[Action]) -> Result<()> {
        let slot = self.slot(name)?;
        let output = self.query(stmt)?;
        if self.columns[slot].ty != Type::Record {
            self.scalar(slot, &output.columns)?;
            self.values[slot] = Value::Null;
            for mut row in output.rows {
                let value = row.pop().expect("one scalar column");
                self.charge(value.bytes())?;
                self.values[slot] = value;
                self.execute(body)?;
            }
            return Ok(());
        }
        if self
            .columns
            .iter()
            .any(|c| c.qualifier.as_deref() == Some(name))
        {
            return Err(SqlError::new("0A000", "expected an unused record variable"));
        }
        let start = self.columns.len();
        self.columns.extend(output.columns.into_iter().map(|mut c| {
            c.qualifier = Some(name.into());
            c
        }));
        self.values[slot] = Value::Null;
        for row in output.rows {
            self.charge(row.iter().map(Value::bytes).sum())?;
            self.values[slot] = record::build(
                self.columns[start..]
                    .iter()
                    .zip(&row)
                    .map(|(c, v)| Ok((c.ty, v.clone()))),
                self.context,
            )?;
            self.values.extend(row);
            self.execute(body)?;
            self.values.truncate(start);
        }
        self.columns.truncate(start);
        Ok(())
    }
    fn execute(&mut self, body: &[Action]) -> Result<()> {
        for action in body {
            self.charge(0)?;
            match action {
                Action::Set(command) => {
                    self.settings.execute(command.clone(), true)?;
                    self.context.scans = self.settings.evaluation_context().scans;
                }
                Action::Perform(expr) => {
                    let value = self.eval(expr, None)?;
                    self.charge(value.bytes())?;
                }
                Action::Into(name, _) | Action::SelectInto(name, _) => {
                    let slot = self.slot(name)?;
                    let stmt = match action {
                        Action::Into(_, expr) => self.dynamic(expr)?,
                        Action::SelectInto(_, query) => Statement::Select((**query).clone()),
                        _ => unreachable!(),
                    };
                    let output = self.query(stmt)?;
                    self.scalar(slot, &output.columns)?;
                    let value = output
                        .rows
                        .into_iter()
                        .next()
                        .and_then(|mut row| row.pop())
                        .unwrap_or(Value::Null);
                    self.charge(value.bytes())?;
                    self.values[slot] = value;
                }
                Action::Assign(name, expr) => {
                    let slot = self.slot(name)?;
                    let value = self.eval(expr, Some(self.columns[slot].ty))?;
                    self.charge(value.bytes())?;
                    self.values[slot] = value;
                }
                Action::If(test, yes, no) => {
                    let choice = self.eval(test, Some(Type::Bool))? == Value::Bool(true);
                    self.execute(if choice { yes } else { no })?;
                }
                Action::For(name, Source::Range(first, last), body) => {
                    let first = self.integer(first, "lower")?;
                    let last = self.integer(last, "upper")?;
                    if self.slot(name).is_ok() {
                        return Err(SqlError::new(
                            "0A000",
                            "shadowed loop variables are unsupported",
                        ));
                    }
                    self.columns.push(Column {
                        qualifier: None,
                        name: name.clone(),
                        ty: Type::Int4,
                    });
                    for i in first..=last {
                        self.charge(0)?;
                        self.values.push(Value::Integer(i.into()));
                        self.execute(body)?;
                        self.values.pop();
                    }
                    self.columns.pop();
                }
                Action::For(name, Source::Query(query), body) => {
                    self.records(name, Statement::Select((**query).clone()), body)?
                }
                Action::For(name, Source::Dynamic(expr), body) => {
                    let stmt = self.dynamic(expr)?;
                    self.records(name, stmt, body)?;
                }
                Action::Raise(severity, format, args) => {
                    let mut message = String::new();
                    let mut args = args.iter();
                    let mut chars = format.chars().peekable();
                    while let Some(c) = chars.next() {
                        if c != '%' || chars.next_if_eq(&'%').is_some() {
                            message.push(c);
                        } else {
                            let arg = args.next().ok_or_else(|| {
                                SqlError::new("42601", "too few parameters specified for RAISE")
                            })?;
                            let text = self.eval(arg, None)?.wire_with_context(self.context);
                            message.push_str(text.as_deref().unwrap_or("<NULL>"));
                            if message.len() > 1024 * 1024 {
                                return Err(SqlError::new("54000", "notice size limit exceeded"));
                            }
                        }
                    }
                    if args.next().is_some() {
                        return Err(SqlError::new(
                            "42601",
                            "too many parameters specified for RAISE",
                        ));
                    }
                    self.charge(message.len())?;
                    let warning = matches!(severity, Severity::Warning);
                    let mut notice =
                        SqlError::new(if warning { "01000" } else { "00000" }, message);
                    notice.warning = warning;
                    notice.info = matches!(severity, Severity::Info);
                    self.notices.push(notice);
                }
            }
        }
        Ok(())
    }
}
