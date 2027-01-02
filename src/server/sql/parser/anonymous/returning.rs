use super::*;
use crate::sql::{Catalog, engine};

const LIMIT: usize = 1024;

pub(in crate::sql) struct Program {
    insert: Statement,
    target: Type,
    condition: Bound,
}

pub(super) fn compile(
    parser: &mut Parser<'_>,
    locals: &[Column],
    context: EvaluationContext,
) -> Result<Program> {
    let [local] = locals else {
        return Err(SqlError::new(
            "0A000",
            "INSERT loop requires a single scalar variable",
        ));
    };
    parser.expect("begin")?;
    parser.expect("loop")?;
    let insert = parser.statement()?;
    if !matches!(&insert,Statement::Insert(_,_,rows,returning,None,queries) if queries.is_empty() && rows.len()==1 && matches!(returning.as_slice(),[crate::sql::parser::InsertReturn::Column(_)]))
    {
        return Err(SqlError::new(
            "0A000",
            "expected one-row INSERT with one RETURNING column",
        ));
    }
    parser.expect("into")?;
    if parser.identifier()? != local.name {
        return Err(parser.fail("unknown RETURNING target"));
    }
    parser.expect(";")?;
    parser.expect("exit")?;
    parser.expect("when")?;
    let condition = bind::boolean_expr(bind::bind_with_context(
        &parser.expr(0)?,
        locals,
        context.into(),
    )?)?;
    parser.expect(";")?;
    parser.expect("end")?;
    parser.expect("loop")?;
    parser.expect(";")?;
    parser.expect("end")?;
    parser.eat(";");
    if parser.cursor != parser.tokens.len() {
        return Err(parser.fail("unexpected syntax after anonymous block"));
    }
    Ok(Program {
        insert,
        target: local.ty,
        condition,
    })
}

impl Program {
    pub(super) fn run(
        &self,
        catalog: &mut Catalog,
        context: EvaluationContext,
        check: impl Fn(&mut Statement) -> Result<()>,
    ) -> Result<bool> {
        let mut statement = self.insert.clone();
        check(&mut statement)?;
        for _ in 0..LIMIT {
            context.check_timeout()?;
            let output = engine::execute_with_context(statement.clone(), catalog, context)?;
            let [row] = output.rows.as_slice() else {
                return Err(SqlError::new(
                    "0A000",
                    "INSERT loop requires one returned row",
                ));
            };
            if row.len() != 1 || output.columns.len() != 1 || self.target != output.columns[0].ty {
                return Err(SqlError::new(
                    "0A000",
                    "INSERT loop requires a matching RETURNING type",
                ));
            }
            if bind::evaluate(&self.condition, row, &[], context)? == Value::Bool(true) {
                return Ok(true);
            }
        }
        Err(SqlError::new(
            "54000",
            "anonymous loop iteration limit exceeded",
        ))
    }
}
