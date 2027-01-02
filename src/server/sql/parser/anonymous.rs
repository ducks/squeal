use super::*;
mod loops;
mod records;
mod returning;

pub(in crate::sql) enum Program {
    Integer(loops::Program),
    Records(records::Program),
    Returning(Box<returning::Program>),
}

impl Program {
    pub(in crate::sql) fn run(
        &self,
        catalog: &mut crate::sql::Catalog,
        context: EvaluationContext,
        notices: &mut Vec<SqlError>,
        settings: &mut crate::sql::settings_state::SettingsState,
        check: impl Fn(&mut Statement) -> Result<()>,
    ) -> Result<bool> {
        match self {
            Self::Integer(block) => block.run(catalog, context, notices, check),
            Self::Returning(block) => block.run(catalog, context, check),
            Self::Records(block) => {
                block.run(catalog, context, notices, settings, check)?;
                Ok(false)
            }
        }
    }
}

use crate::sql::{
    bind::{self, Bound, Column},
    plpgsql::{MAX_BODY_BYTES, MAX_STATEMENTS},
};

enum Action {
    Assign(usize, Bound),
    Notice(bool, String, Vec<Bound>),
}

fn string(parser: &mut Parser<'_>) -> Result<String> {
    let Some(TokenKind::String(s)) = parser.tokens.get(parser.cursor).map(|t| &t.kind) else {
        return Err(parser.fail("expected string literal"));
    };
    parser.cursor += 1;
    Ok(s.clone())
}

pub(super) fn statement(parser: &mut Parser<'_>) -> Result<Statement> {
    Ok(Statement::Do(string(parser)?))
}

pub(in crate::sql) fn execute(
    body: &str,
    context: EvaluationContext,
    notices: &mut Vec<crate::sql::Notice>,
) -> Result<Option<Program>> {
    if body.len() > MAX_BODY_BYTES {
        return Err(SqlError::new("54000", "anonymous block exceeds byte limit"));
    }
    let mut parser = Parser {
        search_path: context.search_path,
        enums: context.enums,
        source: body.chars().collect(),
        tokens: tokenize(body)?,
        cursor: 0,
        depth: 0,
        subquery_count: 0,
        subquery_depth: 0,
        allow_row_cast: false,
        warnings: Vec::new(),
        memberships: None,
    };
    let mut locals: Vec<Column> = Vec::new();
    if parser.eat("declare") {
        while !parser.is("begin") {
            if locals.len() == 64 {
                return Err(SqlError::new("54000", "too many block variables"));
            }
            let name = parser.identifier()?;
            if locals.iter().any(|column| column.name == name) {
                return Err(parser.fail("duplicate declaration"));
            }
            let ty = if parser.eat("record") {
                Type::Record
            } else {
                parser.datatype()?
            };
            if !matches!(
                ty,
                Type::Bool
                    | crate::sql::tid::TYPE
                    | Type::Array(crate::sql::array::Element::Scalar(
                        crate::sql::discovery::Kind::Tid
                    ))
                    | Type::Record
                    | Type::Int4
                    | Type::Oid
                    | Type::Text
                    | Type::Array(super::super::array::Element::Text)
            ) {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported anonymous block variable type",
                ));
            }
            parser.expect(";")?;
            locals.push(Column {
                qualifier: None,
                name,
                ty,
            });
        }
    }
    if locals.iter().any(|c| c.ty == Type::Record)
        || parser.tokens[parser.cursor..].windows(2).any(|pair| {
            matches!((&pair[0].kind, &pair[1].kind), (TokenKind::Word(set), TokenKind::Word(name))
                if set == "set" && matches!(name.as_str(),"enable_seqscan"|"enable_bitmapscan"))
        })
        || parser.tokens[parser.cursor..]
            .iter()
            .any(|token| matches!(&token.kind,TokenKind::Word(word) if word=="execute"))
    {
        return records::compile(&mut parser, locals)
            .map(Program::Records)
            .map(Some);
    }
    if parser.is("begin")
        && matches!(parser.tokens.get(parser.cursor+1).map(|token|&token.kind),Some(TokenKind::Word(name)) if name=="loop")
    {
        return returning::compile(&mut parser, &locals, context)
            .map(Box::new)
            .map(Program::Returning)
            .map(Some);
    }
    if parser.is("begin")
        && matches!(parser.tokens.get(parser.cursor+1).map(|token| &token.kind),Some(TokenKind::Word(name)) if name=="for")
    {
        return loops::compile(&mut parser).map(Program::Integer).map(Some);
    }
    if parser.tokens[parser.cursor..]
        .iter()
        .any(|t| matches!(&t.kind,TokenKind::Word(w) if w=="perform" || w=="select"))
    {
        return records::compile(&mut parser, locals)
            .map(Program::Records)
            .map(Some);
    }
    parser.expect("begin")?;
    let mut actions = Vec::new();
    let bind = |parser: &mut Parser<'_>| {
        bind::bind_with_context(&parser.expr(0)?, &locals, context.into())
    };
    while !parser.eat("end") {
        if actions.len() == MAX_STATEMENTS {
            return Err(SqlError::new("54000", "too many block statements"));
        }
        if parser.eat("raise") {
            let info = parser.eat("info");
            if !info {
                parser.expect("notice")?;
            }
            let format = string(&mut parser)?;
            let mut args = Vec::new();
            while parser.eat(",") {
                if args.len() == 64 {
                    return Err(SqlError::new("54000", "too many notice arguments"));
                }
                args.push(bind(&mut parser)?);
            }
            actions.push(Action::Notice(info, format, args));
        } else if parser.eat("execute") {
            let sql = string(&mut parser)?;
            parser.expect("into")?;
            let name = parser.identifier()?;
            let i = locals
                .iter()
                .position(|c| c.name == name)
                .ok_or_else(|| parser.fail("unknown target"))?;
            let mut inner = Parser {
                search_path: context.search_path,
                enums: context.enums,
                source: sql.chars().collect(),
                tokens: tokenize(&sql)?,
                cursor: 0,
                depth: 0,
                subquery_count: 0,
                subquery_depth: 0,
                allow_row_cast: false,
                warnings: Vec::new(),
                memberships: None,
            };
            inner.expect("select")?;
            let expr = bind::bind_with_context(&inner.expr(0)?, &[], context.into())?;
            inner.eat(";");
            if inner.cursor != inner.tokens.len() {
                return Err(inner.fail("EXECUTE requires one scalar SELECT"));
            }
            actions.push(Action::Assign(i, bind::coerce(expr, locals[i].ty)?));
        } else {
            let name = parser.identifier()?;
            let i = locals
                .iter()
                .position(|column| column.name == name)
                .ok_or_else(|| {
                    SqlError::new("0A000", "expected a variable assignment or RAISE NOTICE")
                })?;
            parser.expect(":")?;
            parser.expect("=")?;
            let value = bind(&mut parser)?;
            let target = locals[i].ty;
            if value.ty != target && value.ty != Type::Unknown {
                return Err(SqlError::new("0A000", "unsupported variable conversion"));
            }
            actions.push(Action::Assign(i, bind::coerce(value, target)?));
        }
        parser.expect(";")?;
    }
    parser.eat(";");
    if parser.cursor != parser.tokens.len() {
        return Err(parser.fail("unexpected syntax after anonymous block"));
    }
    let mut values = vec![Value::Null; locals.len()];
    let mut bytes = 0;
    for action in actions {
        let eval = |expr| bind::evaluate(expr, &values, &[], context);
        match action {
            Action::Assign(i, expr) => {
                let value = eval(&expr)?;
                bytes += value.bytes();
                values[i] = value;
            }
            Action::Notice(info, format, args) => {
                let mut message = String::new();
                let mut args = args.iter();
                let mut chars = format.chars().peekable();
                while let Some(c) = chars.next() {
                    if c != '%' || chars.next_if_eq(&'%').is_some() {
                        message.push(c);
                    } else {
                        let expr = args
                            .next()
                            .ok_or_else(|| parser.fail("too few parameters specified for RAISE"))?;
                        let text = eval(expr)?.wire_with_context(context);
                        message.push_str(text.as_deref().unwrap_or("<NULL>"));
                        if message.len() > 1024 * 1024 {
                            return Err(SqlError::new("54000", "notice size limit exceeded"));
                        }
                    }
                }
                if args.next().is_some() {
                    return Err(parser.fail("too many parameters specified for RAISE"));
                }
                bytes += message.len();
                let mut notice = crate::sql::SqlError::new("00000", message);
                notice.info = info;
                notices.push(notice);
            }
        }
        if bytes > 8 * 1024 * 1024 {
            return Err(SqlError::new(
                "54000",
                "anonymous block memory limit exceeded",
            ));
        }
    }
    Ok(None)
}

// Dynamic statements without an INTO target discard their plan result. Keep
// query strings separate from their execution so each expression sees prior DDL.
pub(in crate::sql) fn table_commands(
    body: &str,
    ctx: EvaluationContext,
) -> Result<Option<Vec<Statement>>> {
    if body.len() > MAX_BODY_BYTES {
        return Ok(None);
    }
    let mut p = statement_parser(body, ctx.enums, ctx.search_path)?;
    if !p.eat("begin") || !p.is("execute") {
        return Ok(None);
    }
    let mut commands = vec![];
    while p.eat("execute") {
        let command = if p.is("format") {
            let query = p.select()?;
            if !matches!(query.items.as_slice(), [Item::Expr(Expr {kind: ExprKind::Call(name, _), ..}, None)] if name == "format")
                || !query.sources.is_empty()
                || !query.unions.is_empty()
                || !query.group_by.is_empty()
                || !query.order.is_empty()
                || query.limit.is_some()
                || query.offset.is_some()
                || query.filter.is_some()
                || query.having.is_some()
            {
                return Err(p.fail("expected a single format expression"));
            }
            Statement::Select(query)
        } else {
            table_command(&string(&mut p)?, ctx)?
        };
        if p.is("into") {
            return Ok(None);
        }
        p.expect(";")?;
        if commands.len() >= MAX_STATEMENTS {
            return Err(SqlError::new("54000", "too many block statements"));
        }
        commands.push(command);
    }
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(p.fail("trailing anonymous block clauses"));
    }
    Ok(Some(commands))
}

pub(in crate::sql) fn table_command(sql: &str, ctx: EvaluationContext) -> Result<Statement> {
    if sql.len() > MAX_BODY_BYTES {
        return Err(SqlError::new("54000", "dynamic command exceeds byte limit"));
    }
    let mut inner = statement_parser(sql, ctx.enums, ctx.search_path)?;
    let explain = inner.eat("explain");
    if explain {
        inner.expect("analyze")?;
    }
    let command = inner.statement()?;
    inner.eat(";");
    let temp = matches!(&command, Statement::Create(name, ..) if !explain && name.schema.as_deref() == Some("pg_temp"));
    if !(temp || matches!(command, Statement::CreateAs(..))) || inner.cursor != inner.tokens.len() {
        return Err(SqlError::new(
            "0A000",
            "expected a single dynamic table command",
        ));
    }
    Ok(command)
}
