// Each command is an independent AST. In particular, the SELECT and
// INSERT operations acquire a new local relation identity after CREATE.
use super::*;
use crate::sql::routines::Definition;

pub(in crate::sql) struct Block(Vec<Statement>);

fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported local SQL block")
}

pub(in crate::sql) fn compile(def: &Definition) -> Result<Option<Block>> {
    let Some(sig) = &def.sql else { return Ok(None) };
    if !sig.plpgsql
        || sig.procedure
        || sig.setof
        || sig.volatility != b'v'
        || !sig.outputs.is_empty()
        || !matches!(
            sig.result,
            Type::Int2 | Type::Int4 | Type::Int8 | Type::Text | Type::Bool | Type::Float8
        )
    {
        return Ok(None);
    }
    let mut p = statement_parser(&def.body, None, crate::sql::SearchPath::Public)?;
    if !p.eat("declare") || !p.tokens.windows(2).any(|w|matches!((&w[0].kind,&w[1].kind),(TokenKind::Word(a),TokenKind::Word(b)) if a=="begin" && b=="create")){return Ok(None)}
    let local = p.identifier()?;
    if p.datatype()? != sig.result {
        return Err(unsupported());
    }
    p.expect(";")?;
    p.expect("begin")?;
    let create = p.statement()?;
    let Statement::Create(name, ..) = &create else {
        return Err(unsupported());
    };
    if name.schema.as_deref() != Some("pg_temp") {
        return Err(unsupported());
    }
    let table = name.name.clone();
    let same =
        |n: &RelationName| n.name == table && n.schema.as_deref().is_none_or(|s| s == "pg_temp");
    let mut steps = vec![create];
    p.expect(";")?;
    while p.is("insert") {
        if steps.len() + 2 >= crate::sql::plpgsql::MAX_STATEMENTS {
            return Err(SqlError::new("54000", "too many local SQL statements"));
        }
        let insert = p.statement()?;
        let Statement::Insert(target, _, rows, returning, None, queries) = &insert else {
            return Err(unsupported());
        };
        if !same(target)
            || !returning.is_empty()
            || !queries.is_empty()
            || !rows.iter().flatten().all(|arg| match arg.kind {
                ExprKind::Literal(..) => true,
                ExprKind::Parameter(n, _) => n > 0 && n <= sig.args.len(),
                _ => false,
            })
        {
            return Err(unsupported());
        }
        steps.push(insert);
        p.expect(";")?;
    }
    p.expect("select")?;
    let start = p.cursor;
    p.expr(0)?;
    let into = p.cursor;
    p.expect("into")?;
    if p.identifier()? != local {
        return Err(unsupported());
    }
    p.tokens.drain(into..p.cursor);
    p.cursor = start;
    let query = p.nested_select()?;
    if !matches!(query.sources.as_slice(),[Source::Table(n,_)] if same(n))
        || !query.memberships.is_empty()
        || !query.unions.is_empty()
    {
        return Err(unsupported());
    }
    steps.push(Statement::Select(query));
    p.expect(";")?;
    let drop = p.statement()?;
    if !matches!(&drop,Statement::Drop(names,false,false) if matches!(names.as_slice(),[n] if same(n)))
    {
        return Err(unsupported());
    }
    steps.push(drop);
    p.expect(";")?;
    p.expect("return")?;
    if p.identifier()? != local {
        return Err(unsupported());
    }
    p.expect(";")?;
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(unsupported());
    }
    Ok(Some(Block(steps)))
}
impl Block {
    pub(in crate::sql) fn instantiate(mut self, args: &[(Value, Type)]) -> Result<Vec<Statement>> {
        for command in &mut self.0 {
            if let Statement::Insert(_, _, rows, ..) = command {
                for arg in rows.iter_mut().flatten() {
                    if let ExprKind::Parameter(n, _) = arg.kind {
                        let (value, ty) = args.get(n - 1).ok_or_else(unsupported)?;
                        arg.kind = ExprKind::Literal(value.clone(), *ty)
                    }
                }
            }
        }
        Ok(self.0)
    }
}

pub(in crate::sql) struct NoticeLoop {
    pub commands: Vec<Statement>,
    pub table: String,
    pub format: String,
}

pub(in crate::sql) fn notice_loop(def: &Definition) -> Result<Option<NoticeLoop>> {
    let Some(sig) = &def.sql else { return Ok(None) };
    if !sig.plpgsql
        || sig.procedure
        || sig.setof
        || sig.volatility != b'v'
        || !sig.outputs.is_empty()
        || !sig.args.is_empty()
        || sig.result != Type::Void
    {
        return Ok(None);
    }
    let mut p = statement_parser(&def.body, None, crate::sql::SearchPath::Public)?;
    if !p.eat("declare") || !p.tokens.windows(2).any(|w|matches!((&w[0].kind,&w[1].kind),(TokenKind::Word(a),TokenKind::Word(b)) if a=="begin" && b=="drop")){return Ok(None)}
    let var = p.identifier()?;
    if p.datatype()? != Type::Int4 {
        return Err(unsupported());
    }
    p.expect(";")?;
    p.expect("begin")?;
    let drop = p.statement()?;
    p.expect(";")?;
    let create = p.statement()?;
    p.expect(";")?;
    let view = p.statement()?;
    p.expect(";")?;
    let Statement::ConditionalDrop(target, "DROP TABLE") = &drop else {
        return Err(unsupported());
    };
    let Statement::CreateAs(name, _, query, ..) = &create else {
        return Err(unsupported());
    };
    let Statement::CreateView(v, body, _, false, _) = &view else {
        return Err(unsupported());
    };
    let same = |n: &RelationName, t: &RelationName| {
        n.name == t.name && n.schema.as_deref().is_none_or(|s| s == "pg_temp")
    };
    let star = |q: &Select| {
        matches!(q.items.as_slice(), [Item::Star(None)])
            && q.memberships.is_empty()
            && q.unions.is_empty()
    };
    if name.schema.as_deref() != Some("pg_temp")
        || v.schema.as_deref() != Some("pg_temp")
        || !matches!(target.as_ref(),Statement::Drop(names,true,false) if matches!(names.as_slice(),[n] if same(n,name)))
        || !matches!(query.sources.as_slice(),[Source::Series(_,args)] if args.iter().all(|e|matches!(e.kind,ExprKind::Literal(Value::Integer(_),Type::Int4))))
        || !matches!(body.sources.as_slice(),[Source::Table(n,_)] if same(n,name))
        || !star(query)
        || !star(body)
    {
        return Err(unsupported());
    }
    let table = name.name.clone();
    p.expect("for")?;
    if p.identifier()? != var {
        return Err(unsupported());
    }
    p.expect("in")?;
    p.expect("select")?;
    // Parse only the SELECT tokens so LOOP cannot become a table alias.
    let end = p.tokens[p.cursor..]
        .iter()
        .position(|t| matches!(&t.kind,TokenKind::Word(s) if s=="loop"))
        .ok_or_else(unsupported)?;
    let rest = p.tokens.split_off(p.cursor + end);
    let select = p.nested_select()?;
    if p.cursor != p.tokens.len()
        || !star(&select)
        || !matches!(select.sources.as_slice(),[Source::Table(n,_)] if same(n,v))
    {
        return Err(unsupported());
    }
    p.tokens.extend(rest);
    p.expect("loop")?;
    p.expect("raise")?;
    p.expect("notice")?;
    let format = p.string_literal()?;
    p.expect(",")?;
    if format.matches('%').count() != 1 || p.identifier()? != var {
        return Err(unsupported());
    }
    p.expect(";")?;
    p.expect("end")?;
    p.expect("loop")?;
    p.expect(";")?;
    p.expect("end")?;
    p.eat(";");
    if p.cursor != p.tokens.len() {
        return Err(unsupported());
    }
    Ok(Some(NoticeLoop {
        commands: vec![drop, create, view, Statement::Select(select)],
        table,
        format,
    }))
}

pub(in crate::sql) struct Formatted {
    pattern: String,
    slots: Vec<usize>,
}

impl Formatted {
    pub(in crate::sql) fn parse(def: &Definition) -> Result<Option<Self>> {
        let Some(sig) = &def.sql else { return Ok(None) };
        if !sig.plpgsql
            || sig.procedure
            || sig.volatility != b'v'
            || sig.variadic
            || sig.args.is_empty()
            || !sig
                .args
                .iter()
                .all(|(name, ty)| name.is_some() && *ty == Type::Text)
            || sig.strict
            || if sig.setof {
                sig.outputs.is_empty()
            } else {
                sig.result != Type::Void || !sig.outputs.is_empty()
            }
        {
            return Ok(None);
        }
        let mut p = statement_parser(&def.body, None, crate::sql::SearchPath::Public)?;
        if !(p.eat("begin")
            && (!sig.setof || p.eat("return") && p.eat("query"))
            && p.eat("execute")
            && p.eat("format"))
        {
            return Ok(None);
        }
        p.expect("(")?;
        let pattern = p.string_literal()?;
        let mut slots = Vec::new();
        while p.eat(",") {
            let name = p.identifier()?;
            slots.push(
                sig.args
                    .iter()
                    .position(|(n, _)| n.as_ref() == Some(&name))
                    .ok_or_else(unsupported)?,
            );
        }
        p.expect(")")?;
        p.expect(";")?;
        p.expect("end")?;
        p.eat(";");
        if p.cursor != p.tokens.len() {
            return Err(unsupported());
        }
        Ok(Some(Self { pattern, slots }))
    }

    pub(in crate::sql) fn render(
        &self,
        args: &[Value],
        context: crate::sql::EvaluationContext,
    ) -> Result<Statement> {
        let args = self
            .slots
            .iter()
            .map(|&i| args.get(i).cloned().ok_or_else(unsupported))
            .collect::<Result<Vec<_>>>()?;
        let command = crate::sql::identifiers::formatting::render(&self.pattern, &args, context)?;
        parse_with_path(&command, context.enums, context.search_path)
    }
}
