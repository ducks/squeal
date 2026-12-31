use super::super::plpgsql::{
    Action, Instruction, MAX_BODY_BYTES, MAX_DEPTH, MAX_STATEMENTS, Program,
};
use super::*;

pub(in crate::sql) fn parse(body: &str) -> Result<Program> {
    if body.len() > MAX_BODY_BYTES {
        return Err(SqlError::new("54000", "function body size limit exceeded"));
    }
    if body.contains('\0') {
        return Err(SqlError::new("42601", "function body contains a zero byte"));
    }
    let mut parser = Parser {
        search_path: super::super::SearchPath::Public,
        enums: None,
        source: body.chars().collect(),
        tokens: tokenize(body)?,
        cursor: 0,
        depth: 0,
        subquery_count: 0,
        subquery_depth: 0,
        warnings: Vec::new(),
        memberships: None,
    };
    let mut locals = Vec::new();
    if parser.eat("declare") {
        while !parser.is("begin") {
            let name = parser.identifier()?;
            if name.starts_with("tg_")
                || locals.contains(&name)
                || locals.len() >= 128
                || parser.datatype()? != Type::Int8
            {
                return Err(unsupported());
            }
            parser.expect(";")?;
            locals.push(name);
        }
    }
    if parser.is("<<") {
        return Err(unsupported());
    }
    parser.expect("begin")?;
    let mut count = 0;
    let instructions = statements(&mut parser, 0, &mut count)?;
    parser.expect("end")?;
    parser.eat(";");
    if parser.cursor != parser.tokens.len() {
        return Err(parser.fail("unexpected syntax after function body"));
    }
    Ok(Program {
        instructions,
        locals,
    })
}

fn unsupported() -> SqlError {
    SqlError::new(
        "0A000",
        "PL/pgSQL operation is outside the supported trigger-body subset",
    )
}

fn statements(
    parser: &mut Parser<'_>,
    depth: usize,
    count: &mut usize,
) -> Result<Vec<Instruction>> {
    if depth > MAX_DEPTH {
        return Err(SqlError::new(
            "54000",
            "function body nesting limit exceeded",
        ));
    }
    let mut result = Vec::new();
    while parser.cursor < parser.tokens.len()
        && !parser.is("end")
        && !parser.is("else")
        && !parser.is("elsif")
    {
        *count += 1;
        if *count > MAX_STATEMENTS {
            return Err(SqlError::new(
                "54000",
                "function body statement limit exceeded",
            ));
        }
        let instruction = if parser.eat("begin") {
            let nested = statements(parser, depth + 1, count)?;
            parser.expect("end")?;
            Instruction::Block(nested)
        } else if parser.eat("execute") {
            let sql = parser.expr(0)?;
            parser.expect("into")?;
            Instruction::ExecuteInto(sql, parser.identifier()?)
        } else if parser.is("insert") {
            let statement = parser.statement()?;
            if !matches!(&statement, Statement::Insert(_,_,_,returning,None) if returning.is_empty())
            {
                return Err(unsupported());
            }
            Instruction::Insert(Box::new(statement))
        } else if parser.eat("new") {
            if !parser.eat(":") {
                return Err(unsupported());
            }
            parser.expect("=")?;
            let expr = parser.expr(0)?;
            let (ExprKind::Call(_, args) | ExprKind::RoutineCall(_, args)) = &expr.kind else {
                return Err(unsupported());
            };
            if !matches!(args.as_slice(),[Expr{kind:ExprKind::Column(None,name),..}] if name=="new")
            {
                return Err(unsupported());
            }
            Instruction::Repack(expr)
        } else if parser.eat("if") {
            let mut branches = Vec::new();
            loop {
                let condition = parser.expr(0)?;
                super::super::plpgsql::validate_condition(&condition, 0)?;
                parser.expect("then")?;
                branches.push((condition, statements(parser, depth + 1, count)?));
                if !parser.eat("elsif") {
                    break;
                }
                *count += 1;
                if *count > MAX_STATEMENTS {
                    return Err(SqlError::new(
                        "54000",
                        "function body statement limit exceeded",
                    ));
                }
            }
            let otherwise = if parser.eat("else") {
                statements(parser, depth + 1, count)?
            } else {
                Vec::new()
            };
            parser.expect("end")?;
            parser.expect("if")?;
            Instruction::If {
                branches,
                otherwise,
            }
        } else if parser.eat("return") {
            let action = if parser.eat("new") {
                Action::Keep
            } else if parser.eat("old") {
                if !parser.is(";") {
                    return Err(unsupported());
                }
                Action::Old
            } else if parser.eat("null") {
                Action::Skip
            } else {
                return Err(unsupported());
            };
            Instruction::Return(action)
        } else if parser.eat("raise") {
            if parser.eat("notice") {
                let fmt = parser.string_literal()?;
                let mut args = Vec::new();
                while parser.eat(",") {
                    let arg = parser.expr(0)?;
                    super::super::plpgsql::validate_condition(&arg, 0)?;
                    args.push(arg);
                }
                let mut chars = fmt.chars().peekable();
                let mut count = 0;
                while let Some(c) = chars.next() {
                    if c == '%' && chars.next_if_eq(&'%').is_none() {
                        count += 1;
                    }
                }
                if count != args.len() {
                    return Err(parser.fail("wrong number of parameters for RAISE"));
                }
                Instruction::Notice(fmt, args)
            } else {
                parser.eat("exception");
                let Some(Token {
                    kind: TokenKind::String(format),
                    ..
                }) = parser.tokens.get(parser.cursor)
                else {
                    return Err(unsupported());
                };
                if parser.tokens.get(parser.cursor + 1).is_some_and(|token| {
                    matches!(&token.kind, TokenKind::Symbol(s) if s == ",")
                        || matches!(&token.kind, TokenKind::Word(s) if s == "using")
                }) {
                    return Err(unsupported());
                }
                let mut message = String::new();
                let mut chars = format.chars();
                while let Some(c) = chars.next() {
                    if c == '%' && chars.next() != Some('%') {
                        return Err(SqlError::new(
                            "42601",
                            "too few parameters specified for RAISE",
                        ));
                    }
                    message.push(c);
                }
                parser.cursor += 1;
                Instruction::Raise(message)
            }
        } else if parser.eat("null") {
            Instruction::Null
        } else {
            return Err(unsupported());
        };
        parser.expect(";")?;
        result.push(instruction);
    }
    Ok(result)
}
