use super::*;

#[derive(Clone, Debug)]
pub enum Command {
    Create(String, RelationName),
    Set(String, u8),
    Drop(String),
}

impl Parser<'_> {
    pub(super) fn login_trigger(&mut self, action: &str) -> Result<Statement> {
        self.expect("trigger")?;
        let name = self.identifier()?;
        let cmd = match action {
            "create" => {
                self.expect("on")?;
                if !self.eat("login") {
                    return Err(SqlError::new(
                        "0A000",
                        "only login event triggers are supported",
                    ));
                }
                self.expect("execute")?;
                if !self.eat("procedure") {
                    self.expect("function")?;
                }
                let func = self.relation_name()?;
                self.expect("(")?;
                self.expect(")")?;
                Command::Create(name, func)
            }
            "alter" => {
                let state = if self.eat("disable") {
                    b'D'
                } else {
                    self.expect("enable")?;
                    if self.eat("always") { b'A' } else { b'O' }
                };
                Command::Set(name, state)
            }
            "drop" => {
                self.eat("restrict");
                Command::Drop(name)
            }
            _ => unreachable!(),
        };
        Ok(Statement::LoginEvent(cmd, "postgres".into()))
    }
}

pub(in crate::sql) enum Step {
    Notice(String),
    Insert(RelationName, Vec<String>, Vec<Expr>),
}

// Compile only literal INSERT values and the login identity. SESSION_USER
// becomes a typed value at execution, never a string interpolated into SQL.
pub(in crate::sql) fn compile(source: &str) -> Result<Vec<Step>> {
    let mut p = statement_parser(source, None, super::super::SearchPath::Public)?;
    let mut steps = Vec::new();
    p.expect("begin")?;
    while !p.eat("end") {
        if steps.len() >= 32 {
            return Err(SqlError::new("54000", "too many login trigger statements"));
        }
        if p.eat("raise") {
            p.expect("notice")?;
            let text = p.string_literal()?;
            if text.contains('%') {
                return Err(SqlError::new(
                    "0A000",
                    "login notice formatting is not supported",
                ));
            }
            steps.push(Step::Notice(text));
        } else if p.eat("insert") {
            p.expect("into")?;
            let name = p.relation_name()?;
            p.expect("(")?;
            let mut columns = vec![p.identifier()?];
            while p.eat(",") {
                columns.push(p.identifier()?);
            }
            p.expect(")")?;
            p.expect("values")?;
            p.expect("(")?;
            let mut inputs = Vec::new();
            loop {
                let expr = p.expr(0)?;
                if !matches!(&expr.kind, ExprKind::Literal(..))
                    && !matches!(&expr.kind,ExprKind::Column(None,n) if n=="session_user")
                {
                    return Err(SqlError::new(
                        "0A000",
                        "login trigger values must be literals or SESSION_USER",
                    ));
                }
                inputs.push(expr);
                if p.eat(")") {
                    break;
                }
                p.expect(",")?;
            }
            steps.push(Step::Insert(name, columns, inputs));
        } else {
            return Err(SqlError::new(
                "0A000",
                "unsupported login trigger statement",
            ));
        }
        p.expect(";")?;
    }
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(p.fail("unexpected event trigger input"));
    }
    Ok(steps)
}
