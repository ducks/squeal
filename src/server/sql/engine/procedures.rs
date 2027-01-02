use super::*;
use crate::sql::{
    parser::{Expr, ExprKind, Item},
    plpgsql, routines,
};

// Walk statements in execution order without recursive CALL frames. Both
// expansion and evaluation are bounded across the entire invocation.
pub(super) fn execute(
    first: Statement,
    catalog: &mut Catalog,
    context: EvaluationContext,
    notices: &mut Vec<crate::sql::Notice>,
) -> Result<Output> {
    let actor = context.role_oid.unwrap_or(10);
    let mut pending = vec![first];
    let mut remaining = plpgsql::MAX_STATEMENTS;
    let mut bytes = 16 * 1024 * 1024usize;
    let mut staged = catalog.clone();
    let mut output = Output::command("CALL");
    while let Some(command) = pending.pop() {
        let Statement::Call(name, args, labels) = command else {
            if actor != 10 {
                staged.authorize_body(&command, actor)?;
            }
            if output.is_query && pending.is_empty() {
                let Statement::Select(query) = command else {
                    return Err(SqlError::new("42P13", "expected final result query"));
                };
                let binding = EvaluationContext {
                    enums: Some(staged.enum_types()),
                    routines: Some(&staged.routines),
                    ..context
                };
                let row = query
                    .items
                    .iter()
                    .zip(&output.columns)
                    .map(|(item, column)| {
                        let Item::Expr(expr, _) = item else {
                            unreachable!()
                        };
                        let value = bind::bind_with_context(expr, &[], binding.into())?;
                        let result = bind::coerce_with_context(value, column.ty, binding.into())?;
                        bind::evaluate(&result, &[], &[], binding)
                    })
                    .collect::<Result<Vec<_>>>()?;
                output.rows.push(row);
            } else {
                execute_with_notices(command, &mut staged, context, notices)?;
            }
            continue;
        };
        if actor != 10
            && (!name.public_visible()
                || args
                    .iter()
                    .any(|arg| !matches!(arg.kind, ExprKind::Literal(..))))
        {
            return Err(SqlError::new("0A000", "unsupported CALL under SET ROLE"));
        }
        let schema = staged.function_schema(&name, context.search_path)?;
        let binding = EvaluationContext {
            enums: Some(staged.enum_types()),
            routines: Some(&staged.routines),
            ..context
        };
        let inputs = args
            .iter()
            .map(|arg| bind::bind_with_context(arg, &[], binding.into()))
            .collect::<Result<Vec<_>>>()?;
        let position = name.position.unwrap_or(1);
        if name.catalog_visible() && staged.routines.named(&schema, &name.name).next().is_none() {
            let expr = Expr {
                kind: ExprKind::Call(name.name.clone(), args),
                position,
            };
            let recognized = bind::bind_with_context(&expr, &[], binding.into()).is_ok()
                || aggregate::bind_aggregate(
                    &expr,
                    &[],
                    &Default::default(),
                    binding.into(),
                    &mut Vec::new(),
                )
                .is_ok_and(|v| v.is_some());
            if recognized {
                let types = inputs
                    .iter()
                    .map(|arg| arg.ty.display_name())
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(
                    SqlError::new("42809", format!("{name}({types}) is not a procedure"))
                        .at(position)
                        .hint("To call a function, use SELECT."),
                );
            }
        }
        let (oid, args, columns) = routines::bind_procedure(
            &name.to_string(),
            staged.routines.named(&schema, &name.name),
            inputs,
            &labels,
            binding.into(),
        )
        .map_err(|e| e.at(position))?;
        if !staged.namespaces.acls.may_execute(actor, oid) {
            return Err(SqlError::new(
                "42501",
                format!("permission denied for procedure {}", name.name),
            ));
        }
        if !columns.is_empty() {
            if remaining != plpgsql::MAX_STATEMENTS {
                return Err(SqlError::new(
                    "0A000",
                    "calling procedures with output arguments is not supported in SQL functions",
                ));
            }
            output.is_query = true;
            output.columns = columns;
        }
        let def = &staged.routines.definitions[&oid];
        let sig = def.sql.as_ref().expect("bound procedure");
        if !sig.plpgsql && (actor != 10 && output.is_query || context.restricted) {
            return Err(SqlError::new(
                "0A000",
                "SQL procedure privileges are unsupported",
            ));
        }
        // Even an empty procedure evaluates every supplied input once.
        let values = args
            .iter()
            .map(|arg| Ok((bind::evaluate(arg, &[], &[], binding)?, arg.ty)))
            .collect::<Result<Vec<_>>>()?;
        if sig.plpgsql {
            continue;
        }
        let mut body = crate::sql::parser::function::sql_procedure(
            &def.body,
            staged.enum_types(),
            sig.args.len(),
        )?;
        remaining = remaining
            .checked_sub(body.len())
            .ok_or_else(|| limit("too many SQL procedure statements"))?;
        // These expressions have no range table, so input names cannot
        // shadow table columns. Keep arguments typed, including NULLs.
        for statement in &mut body {
            let mut replace = |expr: &mut Expr| -> Result<()> {
                view_query::expressions(expr, &mut |e| {
                    let index = match &e.kind {
                        ExprKind::Parameter(n, _) => *n - 1,
                        ExprKind::Column(qualifier, arg)
                            if qualifier.is_none()
                                || sig.atomic_targets.is_some()
                                    && qualifier.as_ref() == Some(&def.name) =>
                        {
                            sig.args
                                .iter()
                                .position(|(n, _)| n.as_ref() == Some(arg))
                                .ok_or_else(|| {
                                    SqlError::new(
                                        "42703",
                                        format!("column \"{arg}\" does not exist"),
                                    )
                                })?
                        }
                        _ => return Ok(()),
                    };
                    let (value, ty) = values.get(index).ok_or_else(|| {
                        SqlError::new("42P02", format!("there is no parameter ${}", index + 1))
                    })?;
                    bytes = bytes
                        .checked_sub(value.bytes())
                        .ok_or_else(|| limit("SQL procedure input is too large"))?;
                    e.kind = ExprKind::Literal(value.clone(), *ty);
                    Ok(())
                })
            };
            match statement {
                Statement::Call(_, args, _) => args.iter_mut().try_for_each(replace)?,
                Statement::Insert(_, _, rows, ..) => {
                    rows.iter_mut().flatten().try_for_each(replace)?
                }
                Statement::Select(query) => {
                    for item in &mut query.items {
                        if let Item::Expr(expr, _) = item {
                            replace(expr)?;
                        }
                    }
                }
                _ => unreachable!(),
            }
        }
        pending.extend(body.into_iter().rev());
    }
    *catalog = staged;
    Ok(output)
}

impl Catalog {
    // A procedure runs as its invoker. Check every expanded statement,
    // including writes reached from a nested CALL, on the staged catalog.
    fn authorize_body(&self, cmd: &Statement, actor: u32) -> Result<()> {
        let unsupported =
            || SqlError::new("0A000", "unsupported procedure statement under SET ROLE");
        let Statement::Insert(name, None, rows, _, None, _) = cmd else {
            return Err(unsupported());
        };
        let table = self.tables.get(&name.name).ok_or_else(unsupported)?;
        if !name.public_visible()
            || !table.triggers.is_empty()
            || !table.rules.is_empty()
            || !table.checks.is_empty()
            || rows.iter().any(|row| {
                row.len() != table.columns.len()
                    || row.iter().any(|e| !matches!(e.kind, ExprKind::Literal(..)))
            })
        {
            return Err(unsupported());
        }
        let oid = *self.relation_oids.get(&name.name).ok_or_else(unsupported)?;
        if !self.namespaces.acls.may_insert(actor, oid) {
            return Err(SqlError::new(
                "42501",
                format!("permission denied for table {}", name.name),
            ));
        }
        Ok(())
    }

    // Bind plain public heap targets during CREATE. Repeat on replay so
    // dropping and recreating a table cannot silently retarget a body.
    pub(super) fn atomic_inserts(
        &self,
        procedure: &str,
        sig: &routines::Signature,
        source: &str,
    ) -> Result<(String, Vec<u32>)> {
        use crate::sql::regclass::quote;
        let mut sql = String::new();
        let mut targets = Vec::new();
        let unsupported = || SqlError::new("0A000", "unsupported SQL-standard procedure INSERT");
        for stmt in
            crate::sql::parser::function::sql_procedure(source, self.enum_types(), sig.args.len())?
        {
            let Statement::Insert(name, columns, rows, ..) = stmt else {
                return Err(unsupported());
            };
            if !name.public_visible() || rows.len() != 1 {
                return Err(unsupported());
            }
            let table = self.tables.get(&name.name).ok_or_else(|| {
                SqlError::new("42P01", format!("relation \"{name}\" does not exist"))
            })?;
            let id = self.relation_oids.get(&name.name).ok_or_else(unsupported)?;
            let row = &rows[0];
            let mut fields: Vec<&Column> = Vec::new();
            if let Some(columns) = columns {
                for c in &columns {
                    if !c.path.is_empty() {
                        return Err(unsupported());
                    }
                    let field =
                        table
                            .columns
                            .iter()
                            .find(|f| f.name == c.name)
                            .ok_or_else(|| {
                                SqlError::new(
                                    "42703",
                                    format!("column \"{}\" does not exist", c.name),
                                )
                            })?;
                    if fields.iter().any(|f| f.name == field.name) {
                        return Err(SqlError::new("42701", "column specified more than once"));
                    }
                    fields.push(field);
                }
            } else {
                fields.extend(table.columns.iter().take(row.len()));
            }
            if fields.len() != row.len() {
                return Err(SqlError::new("42601", "invalid INSERT column count"));
            }
            let mut rendered = Vec::new();
            for (expr, field) in row.iter().zip(&fields) {
                let (text, ty) = match &expr.kind {
                    ExprKind::Column(prefix, n)
                        if prefix.as_deref().is_none_or(|p| p == procedure) =>
                    {
                        let (_, ty) = sig
                            .args
                            .iter()
                            .find(|(name, _)| name.as_ref() == Some(n))
                            .ok_or_else(|| {
                                SqlError::new("42703", format!("column \"{n}\" does not exist"))
                            })?;
                        (format!("{}.{}", quote(procedure), quote(n)), *ty)
                    }
                    ExprKind::Literal(Value::Integer(i), ty) => (i.to_string(), *ty),
                    ExprKind::Literal(Value::Text(value), Type::Unknown) => {
                        (format!("'{}'::text", value.replace('\'', "''")), Type::Text)
                    }
                    ExprKind::Cast(inner, Type::Text, ..) => {
                        let ExprKind::Literal(Value::Text(value), _) = &inner.kind else {
                            return Err(unsupported());
                        };
                        (format!("'{}'::text", value.replace('\'', "''")), Type::Text)
                    }
                    _ => return Err(unsupported()),
                };
                if !routines::implicit(ty, field.ty) {
                    return Err(SqlError::new("42804", "procedure INSERT type mismatch"));
                }
                rendered.push(text);
            }
            let cols = fields
                .iter()
                .map(|f| quote(&f.name))
                .collect::<Vec<_>>()
                .join(", ");
            sql.push_str(&format!(
                " INSERT INTO {} ({cols})\n   VALUES ({});\n",
                quote(&name.name),
                rendered.join(", ")
            ));
            targets.push(*id);
        }
        Ok((sql, targets))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    #[test]
    fn recursive_call_budget_rolls_back_preceding_inserts() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE audit(i int)", &mut catalog).unwrap();
        run("CREATE PROCEDURE repeat_it(n int) LANGUAGE SQL AS $$INSERT INTO audit VALUES(n); CALL repeat_it(n+1);$$",&mut catalog).unwrap();
        let error = run("CALL repeat_it(0)", &mut catalog).err().unwrap();
        assert_eq!(error.code, "54000");
        assert!(
            run("SELECT * FROM audit", &mut catalog)
                .unwrap()
                .rows
                .is_empty()
        );
    }
}
