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
    if !matches!(&drop,Statement::Drop(names,false) if matches!(names.as_slice(),[n] if same(n))) {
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
