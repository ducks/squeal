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
        allow_row_cast: false,
        warnings: Vec::new(),
        memberships: None,
    };
    let mut locals = Vec::new();
    let mut records = Vec::new();
    if parser.eat("declare") {
        while !parser.is("begin") {
            let name = parser.identifier()?;
            if name.starts_with("tg_")
                || locals.contains(&name)
                || records.contains(&name)
                || locals.len() + records.len() >= 128
            {
                return Err(unsupported());
            }
            if parser.eat("record") {
                if matches!(name.as_str(), "new" | "old") {
                    return Err(unsupported());
                }
                records.push(name);
            } else if parser.datatype()? == Type::Int8 {
                locals.push(name);
            } else {
                return Err(unsupported());
            }
            parser.expect(";")?;
        }
    }
    if parser.is("<<") {
        return Err(unsupported());
    }
    parser.expect("begin")?;
    let mut count = 0;
    let instructions = statements(&mut parser, 0, &mut count, &records)?;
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
    records: &[String],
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
            let nested = statements(parser, depth + 1, count, records)?;
            parser.expect("end")?;
            Instruction::Block(nested)
        } else if parser.eat("for") {
            if depth != 0 {
                return Err(unsupported());
            }
            let target = parser.identifier()?;
            if !records.contains(&target) {
                return Err(SqlError::new(
                    "42601",
                    "loop variable of loop over rows must be a record variable or list of scalar variables",
                ));
            }
            parser.expect("in")?;
            parser.expect("select")?;
            // LOOP is a legal SQL alias. End the SELECT token stream at the
            // procedural delimiter so it cannot be consumed as a table alias.
            let end = (parser.cursor..parser.tokens.len())
                .find(|&i| matches!(&parser.tokens[i].kind,TokenKind::Word(s) if s=="loop"))
                .ok_or_else(unsupported)?;
            let tail = parser.tokens.split_off(end);
            let query = Box::new(parser.select()?);
            if parser.cursor != end {
                return Err(unsupported());
            }
            parser.tokens.extend(tail);
            parser.expect("loop")?;
            let body = statements(parser, depth + 1, count, records)?;
            parser.expect("end")?;
            parser.expect("loop")?;
            if !body.iter().all(|i| {
                matches!(
                    i,
                    Instruction::Message { .. } | Instruction::Null | Instruction::Raise(_)
                )
            }) {
                return Err(unsupported());
            }
            Instruction::ForRecord {
                query,
                target,
                body,
            }
        } else if parser.is("with") || parser.is("select") {
            if depth != 0 {
                return Err(unsupported());
            }
            record_select(parser, records)?
        } else if parser.eat("execute") {
            let sql = parser.expr(0)?;
            parser.expect("into")?;
            Instruction::ExecuteInto(sql, parser.identifier()?)
        } else if parser.is("insert") {
            let statement = parser.statement()?;
            if !matches!(&statement, Statement::Insert(_,_,_,returning,None,queries) if returning.is_empty() && queries.is_empty())
            {
                return Err(unsupported());
            }
            Instruction::Insert(Box::new(statement))
        } else if parser.eat("new") {
            if parser.eat(".") {
                let field = parser.identifier()?;
                parser.eat(":");
                parser.expect("=")?;
                let value = parser.expr(0)?;
                super::super::plpgsql::validate_condition(&value, 0)?;
                Instruction::Assign(field, value)
            } else {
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
            }
        } else if parser.eat("if") {
            let mut branches = Vec::new();
            loop {
                let condition = parser.expr(0)?;
                super::super::plpgsql::validate_condition(&condition, 0)?;
                parser.expect("then")?;
                branches.push((condition, statements(parser, depth + 1, count, records)?));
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
                statements(parser, depth + 1, count, records)?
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
            let info = parser.eat("info");
            if info || parser.eat("notice") {
                let fmt = parser.string_literal()?;
                let mut args = Vec::new();
                while parser.eat(",") {
                    let arg = parser.expr(0)?;
                    let field = match &arg.kind {
                        ExprKind::Cast(inner, Type::Text, ..) => &inner.kind,
                        kind => kind,
                    };
                    if !matches!(field, ExprKind::Column(Some(name), _) if records.contains(name)) {
                        super::super::plpgsql::validate_condition(&arg, 0)?;
                    }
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
                Instruction::Message { fmt, args, info }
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

// For a row projection the CTE is the executable query. The consumer is
// evaluated against its first row, following non-STRICT SELECT INTO.
fn record_select(parser: &mut Parser<'_>, records: &[String]) -> Result<Instruction> {
    let cte = if parser.eat("with") {
        let name = parser.identifier()?;
        parser.expect("as")?;
        parser.expect("(")?;
        parser.expect("select")?;
        let query = parser.select()?;
        parser.expect(")")?;
        Some((name, query))
    } else {
        None
    };
    parser.expect("select")?;
    parser.expect("into")?;
    let target = parser.identifier()?;
    if !records.contains(&target) {
        return Err(SqlError::new(
            "42601",
            format!(r#""{target}" is not a known variable"#),
        ));
    }
    let select = parser.select()?;
    let (query, json_field) = if let Some((name, inner)) = cte {
        if select.distinct
            || !select.distinct_on.is_empty()
            || !select.unions.is_empty()
            || !select.memberships.is_empty()
            || select.filter.is_some()
            || !select.group_by.is_empty()
            || select.having.is_some()
            || !select.order.is_empty()
            || select.limit.is_some()
            || select.offset.is_some()
        {
            return Err(unsupported());
        }
        let [Source::Table(source, alias)] = select.sources.as_slice() else {
            return Err(unsupported());
        };
        if source.schema.is_some() || source.name != name {
            return Err(unsupported());
        }
        let [Item::Expr(expr, field)] = select.items.as_slice() else {
            return Err(unsupported());
        };
        let ExprKind::Call(function, args) = &expr.kind else {
            return Err(unsupported());
        };
        if function != "to_jsonb"
            || !matches!(args.as_slice(), [Expr { kind: ExprKind::Column(None, var), .. }] if var == alias.as_ref().unwrap_or(&name))
        {
            return Err(unsupported());
        }
        (
            inner,
            Some(field.clone().unwrap_or_else(|| function.clone())),
        )
    } else {
        (select, None)
    };
    Ok(Instruction::SelectInto {
        target,
        query: Box::new(query),
        json_field,
    })
}
