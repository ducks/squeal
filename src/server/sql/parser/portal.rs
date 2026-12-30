// Small procedural programs for cursor OPEN/FETCH and dynamic CLOSE.
use super::*;
use crate::sql::{
    bind::{self, Bound, Column},
    engine,
    routines::Signature,
};

#[derive(Debug)]
pub(in crate::sql) struct Block {
    pub name: String,
    pub query: Box<Select>,
    pub locking: bool,
    pub notice: Option<String>,
}

#[derive(Debug)]
pub(in crate::sql) enum Program {
    Open(Block, i64, bool),
    Execute {
        condition: Bound,
        exists: Option<Box<Select>>,
        command: Box<Bound>,
        result: Bound,
    },
}

fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported procedural cursor program")
}
fn open(p: &mut Parser<'_>) -> Result<Block> {
    p.expect("declare")?;
    let var = p.identifier()?;
    p.expect("refcursor")?;
    p.eat(":");
    p.expect("=")?;
    let name = p.string_literal()?;
    p.expect(";")?;
    let fetch = if p.is("begin") {
        None
    } else {
        let local = p.identifier()?;
        if p.datatype()? != Type::Int4 || local == var {
            return Err(unsupported());
        }
        p.expect(";")?;
        Some(local)
    };
    p.expect("begin")?;
    p.expect("open")?;
    if p.identifier()? != var {
        return Err(unsupported());
    }
    p.expect("for")?;
    if !p.is("select") {
        return Err(unsupported());
    }
    let (query, locking) = match p.statement()? {
        Statement::Select(s) => (Box::new(s), false),
        Statement::LockRows(s) => (s, true),
        _ => return Err(unsupported()),
    };
    p.expect(";")?;
    let notice = if let Some(local) = fetch {
        p.expect("fetch")?;
        if p.identifier()? != var {
            return Err(unsupported());
        }
        p.expect("into")?;
        if p.identifier()? != local {
            return Err(unsupported());
        }
        p.expect(";")?;
        p.expect("raise")?;
        p.expect("notice")?;
        let fmt = p.string_literal()?;
        p.expect(",")?;
        if p.identifier()? != local || fmt.matches('%').count() != 1 {
            return Err(unsupported());
        }
        p.expect(";")?;
        Some(fmt)
    } else {
        None
    };
    Ok(Block {
        name,
        query,
        locking,
        notice,
    })
}
fn is_cursor(p: &Parser<'_>) -> bool {
    p.is("declare")
        && matches!(p.tokens.get(p.cursor+2).map(|t|&t.kind),Some(TokenKind::Word(t)) if t=="refcursor")
}
fn end(p: &mut Parser<'_>) -> Result<()> {
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(unsupported());
    }
    Ok(())
}
pub(in crate::sql) fn anonymous(body: &str, context: EvaluationContext) -> Result<Option<Block>> {
    if body.len() > crate::sql::plpgsql::MAX_BODY_BYTES {
        return Ok(None);
    }
    let mut p = statement_parser(body, context.enums, context.search_path)?;
    if !is_cursor(&p) {
        return Ok(None);
    }
    let block = open(&mut p)?;
    end(&mut p)?;
    Ok(Some(block))
}

fn replace_exists(expr: &mut Expr) -> Result<()> {
    match &mut expr.kind {
        ExprKind::Binary(_, left, right) => {
            replace_exists(left)?;
            replace_exists(right)?;
        }
        ExprKind::Not(inner) => replace_exists(inner)?,
        ExprKind::Exists(0, keys) if keys.is_empty() => {
            expr.kind = ExprKind::Column(None, "\0exists".into())
        }
        ExprKind::Exists(..) => return Err(unsupported()),
        _ => (),
    }
    Ok(())
}

pub(in crate::sql) fn compile(body: &str, sig: &Signature) -> Result<Option<Program>> {
    if !sig.plpgsql || sig.result != Type::Int4 {
        return Ok(None);
    }
    let mut p = statement_parser(body, None, crate::sql::SearchPath::Public)?;
    if is_cursor(&p) {
        if !sig.args.is_empty() {
            return Err(unsupported());
        }
        let block = open(&mut p)?;
        p.expect("return")?;
        let result = p.sequence_integer()?;
        i32::try_from(result).map_err(|_| unsupported())?;
        p.expect(";")?;
        end(&mut p)?;
        return Ok(Some(Program::Open(block, result, sig.volatility == b'v')));
    }
    // Scalar IF ... THEN RETURN functions need the normal type registry
    // when parsing conditions. Only probe dynamic cursor programs here.
    if !p.eat("begin")
        || !p.eat("if")
        || !p
            .tokens
            .iter()
            .any(|token| matches!(&token.kind, TokenKind::Word(word) if word == "execute"))
    {
        return Ok(None);
    }
    p.memberships = Some(vec![]);
    let mut condition = p.expr(0)?;
    let mut queries = p.memberships.take().unwrap();
    let exists = if let Some(query) = queries.pop() {
        if !queries.is_empty()
            || !matches!(query.sources.as_slice(),[Source::Table(name,_)] if name.catalog_visible() && name.name=="pg_cursors")
            || !query.memberships.is_empty()
            || !query.unions.is_empty()
        {
            return Err(unsupported());
        }
        replace_exists(&mut condition)?;
        Some(Box::new(query))
    } else {
        None
    };
    p.expect("then")?;
    p.expect("execute")?;
    let command = p.expr(0)?;
    for token in [";", "end", "if", ";", "return"] {
        p.expect(token)?
    }
    let result = p.expr(0)?;
    p.expect(";")?;
    end(&mut p)?;
    let mut columns = sig
        .args
        .iter()
        .map(|(n, ty)| Column {
            qualifier: None,
            name: n.clone().unwrap_or_default(),
            ty: *ty,
        })
        .collect::<Vec<_>>();
    columns.push(Column {
        qualifier: None,
        name: "\0exists".into(),
        ty: Type::Bool,
    });
    let bind_arg = |e: &Expr| bind::bind_with_context(e, &columns, Default::default());
    Ok(Some(Program::Execute {
        condition: bind::boolean_expr(bind_arg(&condition)?)?,
        exists,
        command: Box::new(bind::coerce(bind_arg(&command)?, Type::Text)?),
        result: bind::coerce(bind_arg(&result)?, sig.result)?,
    }))
}

impl Program {
    pub(in crate::sql) fn invoke(
        &self,
        values: &[Value],
        context: EvaluationContext,
    ) -> Result<Value> {
        let frame = context.portals.ok_or_else(unsupported)?;
        match self {
            Self::Open(block, result, volatile) => {
                if block.locking && !volatile {
                    return Err(SqlError::new(
                        "0A000",
                        "SELECT FOR UPDATE is not allowed in a non-volatile function",
                    ));
                }
                frame.open(block, context)?;
                Ok(Value::Integer(*result))
            }
            Self::Execute {
                condition,
                exists,
                command,
                result,
            } => {
                let mut row = values.to_vec();
                let found = if let Some(select) = exists {
                    let catalog = engine::Catalog::default().with_cursors(frame.rows());
                    let plan = engine::prepare_select_with_parameters_with_context(
                        (**select).clone(),
                        &catalog,
                        &[],
                        context.into(),
                    )?;
                    !plan.execute_with_context(&[], context)?.rows.is_empty()
                } else {
                    false
                };
                row.push(Value::Bool(found));
                if bind::evaluate(condition, &row, values, context)? == Value::Bool(true) {
                    let Value::Text(sql) = bind::evaluate(command, &row, values, context)? else {
                        return Err(unsupported());
                    };
                    let Statement::Cursor(cmd) = parse(&sql)? else {
                        return Err(unsupported());
                    };
                    let CursorCommand::Close(name) = *cmd else {
                        return Err(unsupported());
                    };
                    frame.close(name)?;
                }
                bind::evaluate(result, &row, values, context)
            }
        }
    }
}
