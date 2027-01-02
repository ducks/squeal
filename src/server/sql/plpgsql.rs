use super::array::{Array, Dimension, Element};
use super::bind::{self, Column};
use super::engine::{self, Catalog};
use super::parser::{self, Expr, ExprKind};
use super::types::*;

pub(super) const MAX_BODY_BYTES: usize = 64 * 1024;
pub(super) const MAX_DEPTH: usize = 32;
pub(super) const MAX_STATEMENTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Keep,
    Old,
    Skip,
}

#[derive(Clone, Debug)]
pub(super) enum Instruction {
    ExecuteInto(Expr, String),
    Insert(Box<parser::Statement>),
    Return(Action),
    Raise(String),
    Message {
        fmt: String,
        args: Vec<Expr>,
        info: bool,
    },
    ForRecord {
        query: Box<parser::Select>,
        target: String,
        body: Vec<Instruction>,
    },
    SelectInto {
        query: Box<parser::Select>,
        target: String,
        json_field: Option<String>,
    },
    Repack(Expr),
    Assign(String, Expr),
    Null,
    Block(Vec<Instruction>),
    If {
        branches: Vec<(Expr, Vec<Instruction>)>,
        otherwise: Vec<Instruction>,
    },
}

#[derive(Clone, Debug)]
pub(super) struct Program {
    pub(super) locals: Vec<String>,
    pub(super) instructions: Vec<Instruction>,
}

impl Program {
    pub(super) fn compile(body: &str) -> Result<Self> {
        parser::parse_trigger_body(body)
    }

    #[cfg(test)]
    pub(super) fn invoke(
        &self,
        columns: &[Column],
        row: &[Value],
        context: EvaluationContext<'_>,
    ) -> Result<Action> {
        self.invoke_event(columns, &mut row.to_vec(), context, "INSERT", false)
    }

    pub(super) fn invoke_event(
        &self,
        columns: &[Column],
        row: &mut [Value],
        context: EvaluationContext<'_>,
        operation: &str,
        after: bool,
    ) -> Result<Action> {
        if columns.len() != row.len() || columns.len() > 128 {
            return Err(SqlError::new("XX000", "invalid trigger row descriptor"));
        }
        let mut columns: Vec<_> = columns
            .iter()
            .map(|column| Column {
                qualifier: Some(if operation == "DELETE" { "old" } else { "new" }.into()),
                name: column.name.clone(),
                ty: column.ty,
            })
            .collect();
        let mut values = row.to_vec();
        for (name, value) in [
            ("tg_op", operation),
            ("tg_when", if after { "AFTER" } else { "BEFORE" }),
        ] {
            columns.push(Column {
                qualifier: None,
                name: name.into(),
                ty: Type::Text,
            });
            values.push(Value::Text(value.into()));
        }
        let action = self.run(&mut columns, &mut values, context, None)?;
        if !after && action == Action::Keep {
            for (field, value) in row.iter_mut().zip(values) {
                *field = value;
            }
        }
        Ok(action)
    }

    pub(super) fn invoke_truncate(
        &self,
        catalog: &mut Catalog,
        context: EvaluationContext<'_>,
        table: &str,
        name: &str,
        after: bool,
        args: Vec<String>,
    ) -> Result<()> {
        if self.instructions.iter().any(|i| {
            matches!(
                i,
                Instruction::SelectInto { .. } | Instruction::ForRecord { .. }
            )
        }) {
            return self.invoke_statement(context, |select| {
                engine::execute_with_context(parser::Statement::Select(select), catalog, context)
            });
        }
        let mut columns = Vec::new();
        let mut values = Vec::new();
        for (key, text, ty) in [
            ("tg_op", "TRUNCATE", Type::Text),
            ("tg_level", "STATEMENT", Type::Text),
            (
                "tg_when",
                if after { "AFTER" } else { "BEFORE" },
                Type::Text,
            ),
            ("tg_table_name", table, Type::Name),
            ("tg_name", name, Type::Name),
        ] {
            columns.push(Column {
                qualifier: None,
                name: key.into(),
                ty,
            });
            values.push(Value::Text(text.into()));
        }
        columns.push(Column {
            qualifier: None,
            name: "tg_nargs".into(),
            ty: Type::Int4,
        });
        values.push(Value::Integer(args.len() as i64));
        columns.push(Column {
            qualifier: None,
            name: "tg_argv".into(),
            ty: Type::Array(Element::Text),
        });
        values.push(if args.is_empty() {
            Value::Null
        } else {
            Value::Array(Box::new(Array {
                element: Element::Text,
                dimensions: vec![Dimension {
                    length: args.len(),
                    lower: 0,
                }],
                values: args.into_iter().map(Value::Text).collect(),
            }))
        });
        self.run(&mut columns, &mut values, context, Some(catalog))?;
        Ok(())
    }

    fn run(
        &self,
        columns: &mut Vec<Column>,
        values: &mut Vec<Value>,
        context: EvaluationContext<'_>,
        catalog: Option<&mut Catalog>,
    ) -> Result<Action> {
        for name in &self.locals {
            columns.push(Column {
                qualifier: None,
                name: name.clone(),
                ty: Type::Int8,
            });
            values.push(Value::Null);
        }
        execute(&self.instructions, columns, values, context, catalog)?.ok_or_else(|| {
            SqlError::new(
                "2F005",
                "control reached end of trigger procedure without RETURN",
            )
        })
    }
}

fn scalar(ty: Type) -> bool {
    matches!(
        ty,
        Type::Unknown
            | Type::Bool
            | Type::Int2
            | Type::Int4
            | Type::Int8
            | Type::Text
            | Type::Varchar(_)
            | Type::Name
    )
}

pub(super) fn validate_condition(expr: &Expr, depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(SqlError::new(
            "54000",
            "trigger condition nesting limit exceeded",
        ));
    }
    let child = |expr| validate_condition(expr, depth + 1);
    match &expr.kind {
        ExprKind::Literal(_, ty) if scalar(*ty) => Ok(()),
        ExprKind::Column(Some(qualifier), _) if matches!(qualifier.as_str(), "new" | "old") => {
            Ok(())
        }
        ExprKind::Column(None, _) => Ok(()),
        ExprKind::In(value, args, _) => {
            child(value)?;
            args.iter().try_for_each(child)
        }
        ExprKind::UnaryMinus(inner)
        | ExprKind::Field(inner, _)
        | ExprKind::BitNot(inner)
        | ExprKind::UnaryPlus(inner)
        | ExprKind::Not(inner)
        | ExprKind::Is(inner, ..) => child(inner),
        ExprKind::Cast(inner, ty, ..) if scalar(*ty) => child(inner),
        ExprKind::Binary(op, left, right)
            if matches!(
                op.as_str(),
                "[]" | "and" | "or" | "=" | "<>" | "!=" | "<" | ">" | "<=" | ">="
            ) =>
        {
            child(left)?;
            child(right)
        }
        _ => Err(SqlError::new(
            "0A000",
            "expression is outside the supported trigger-body subset",
        )),
    }
}

fn statement_only() -> SqlError {
    SqlError::new("0A000", "SQL in row trigger bodies is not supported")
}

fn command_text(
    expr: &Expr,
    columns: &[Column],
    row: &[Value],
    context: EvaluationContext<'_>,
) -> Result<String> {
    let text = match &expr.kind {
        ExprKind::Binary(op, l, r) if op == "||" => {
            command_text(l, columns, row, context)? + &command_text(r, columns, row, context)?
        }
        ExprKind::Call(name, args) if name == "quote_ident" && args.len() == 1 => {
            super::regclass::quote(&command_text(&args[0], columns, row, context)?)
        }
        ExprKind::RoutineCall(name, args)
            if name.schema.is_none() && name.name == "quote_ident" && args.len() == 1 =>
        {
            super::regclass::quote(&command_text(&args[0], columns, row, context)?)
        }
        _ => {
            validate_condition(expr, 0)?;
            let bound = bind::bind_with_context(expr, columns, context.into())?;
            match bind::evaluate(&bound, row, &[], context)? {
                Value::Text(s) => s,
                Value::Null => {
                    return Err(SqlError::new(
                        "22004",
                        "query string argument of EXECUTE is null",
                    ));
                }
                _ => return Err(SqlError::new("0A000", "trigger EXECUTE requires text")),
            }
        }
    };
    if text.len() > MAX_BODY_BYTES {
        return Err(SqlError::new("54000", "trigger query too long"));
    }
    Ok(text)
}

fn execute(
    instructions: &[Instruction],
    columns: &[Column],
    row: &mut [Value],
    context: EvaluationContext<'_>,
    mut catalog: Option<&mut Catalog>,
) -> Result<Option<Action>> {
    for instruction in instructions {
        let action = match instruction {
            Instruction::ExecuteInto(sql, target) => {
                let catalog = catalog.as_deref_mut().ok_or_else(statement_only)?;
                let index = columns
                    .iter()
                    .position(|c| c.name == *target && c.ty == Type::Int8)
                    .ok_or_else(|| {
                        SqlError::new("42601", format!("\"{target}\" is not a known variable"))
                    })?;
                let text = command_text(sql, columns, row, context)?;
                let stmt = parser::parse_with_path(&text, context.enums, context.search_path)?;
                if !matches!(stmt, parser::Statement::Select(_)) {
                    return Err(SqlError::new("0A000", "trigger EXECUTE requires SELECT"));
                }
                let output = engine::execute_with_context(stmt, catalog, context)?;
                if output.columns.len() != 1
                    || !matches!(output.columns[0].ty, Type::Int2 | Type::Int4 | Type::Int8)
                {
                    return Err(SqlError::new(
                        "0A000",
                        "trigger EXECUTE requires one integer column",
                    ));
                }
                row[index] = output
                    .rows
                    .into_iter()
                    .next()
                    .and_then(|mut r| r.pop())
                    .unwrap_or(Value::Null);
                None
            }
            Instruction::Insert(stmt) => {
                let catalog = catalog.as_deref_mut().ok_or_else(statement_only)?;
                let mut stmt = *stmt.clone();
                let parser::Statement::Insert(_, _, inputs, ..) = &mut stmt else {
                    unreachable!()
                };
                for expr in inputs.iter_mut().flatten() {
                    if matches!(expr.kind, ExprKind::Default) {
                        continue;
                    }
                    validate_condition(expr, 0)?;
                    let bound = bind::bind_with_context(expr, columns, context.into())?;
                    expr.kind =
                        ExprKind::Literal(bind::evaluate(&bound, row, &[], context)?, bound.ty);
                }
                engine::execute_with_context(stmt, catalog, context)?;
                None
            }
            Instruction::Return(action) => Some(*action),
            Instruction::Raise(message) => return Err(SqlError::new("P0001", message)),
            Instruction::Assign(name, expr) => {
                let width = columns.iter().take_while(|c| c.qualifier.is_some()).count();
                if !matches!(row.get(width..width+2),Some([Value::Text(op),Value::Text(timing)]) if op=="INSERT"&&timing=="BEFORE")
                {
                    return Err(SqlError::new(
                        "0A000",
                        "NEW field assignment requires a BEFORE INSERT trigger",
                    ));
                }
                let i = columns[..width]
                    .iter()
                    .position(|c| c.name == *name)
                    .ok_or_else(|| {
                        SqlError::new("42703", format!(r#"record "new" has no field "{name}""#))
                    })?;
                let ty = columns[i].ty;
                if !scalar(ty) {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported trigger assignment type",
                    ));
                }
                let bound = bind::bind_with_context(expr, columns, context.into())?;
                let bound = bind::coerce_with_context(bound, ty, context.into())?;
                row[i] = bind::evaluate(&bound, row, &[], context)?;
                None
            }
            Instruction::Repack(expr) => {
                let bound = bind::bind_with_context(expr, columns, context.into())?;
                if bound.ty != Type::Record {
                    return Err(SqlError::new(
                        "42804",
                        "trigger assignment requires a record",
                    ));
                }
                let Value::Record(record) = bind::evaluate(&bound, row, &[], context)? else {
                    return Err(SqlError::new(
                        "0A000",
                        "null record assignment is not supported",
                    ));
                };
                let width = columns.iter().take_while(|c| c.qualifier.is_some()).count();
                if width != record.len()
                    || (0..width).any(|i| record.field(i + 1) != Some((columns[i].ty, &row[i])))
                {
                    return Err(SqlError::new(
                        "0A000",
                        "trigger assignment cannot change row values",
                    ));
                }
                None
            }
            Instruction::Message { fmt, args, info } => {
                emit(fmt, args, *info, columns, row, context)?;
                None
            }
            Instruction::SelectInto { .. } | Instruction::ForRecord { .. } => {
                return Err(statement_only());
            }
            Instruction::Null => None,
            Instruction::Block(nested) => {
                execute(nested, columns, row, context, catalog.as_deref_mut())?
            }
            Instruction::If {
                branches,
                otherwise,
            } => {
                let mut selected = otherwise.as_slice();
                for (condition, body) in branches {
                    // Resolve each reached expression against this invocation's record.
                    // An unreachable statement must not fail on an absent NEW field.
                    let bound = bind::bind_with_context(condition, columns, context.into())?;
                    if !matches!(bound.ty, Type::Bool | Type::Unknown) {
                        return Err(SqlError::new(
                            "0A000",
                            "non-boolean PL/pgSQL conditions are not supported",
                        ));
                    }
                    let bound = bind::boolean_expr(bound)?;
                    match bind::evaluate(&bound, row, &[], context)? {
                        Value::Bool(true) => {
                            selected = body;
                            break;
                        }
                        Value::Bool(false) | Value::Null => {}
                        _ => {
                            return Err(SqlError::new(
                                "XX000",
                                "trigger condition did not return boolean",
                            ));
                        }
                    }
                }
                execute(selected, columns, row, context, catalog.as_deref_mut())?
            }
        };
        if action.is_some() {
            return Ok(action);
        }
    }
    Ok(None)
}

fn emit(
    fmt: &str,
    args: &[Expr],
    info: bool,
    columns: &[Column],
    row: &[Value],
    context: EvaluationContext,
) -> Result<()> {
    let mut message = String::new();
    let mut chars = fmt.chars().peekable();
    let mut args = args.iter();
    while let Some(c) = chars.next() {
        if c != '%' || chars.next_if_eq(&'%').is_some() {
            message.push(c);
            continue;
        }
        let expr = args.next().expect("checked format");
        let bound = bind::bind_with_context(expr, columns, context.into())?;
        let value = bind::evaluate(&bound, row, &[], context)?;
        message.push_str(
            value
                .wire_with_context(context)
                .as_deref()
                .unwrap_or("<NULL>"),
        );
        if message.len() > MAX_BODY_BYTES {
            return Err(SqlError::new("54000", "trigger notice too long"));
        }
    }

    let tx = context
        .txid
        .ok_or_else(|| SqlError::new("0A000", "routine notices require a session"))?;
    if info {
        tx.info(&message)
    } else {
        tx.notice(&message)
    }
}

fn row_json(columns: &[Column], values: Vec<Value>) -> Result<Value> {
    let mut json = String::from("{");
    for (index, (column, value)) in columns.iter().zip(values).enumerate() {
        super::json::check_value(column.ty)?;
        if index != 0 {
            json.push(',');
        }
        super::jsonb::write_string(&column.name, &mut json);
        json.push(':');
        super::json::append(&mut json, value)?;
    }
    json.push('}');
    Ok(Value::Jsonb(Box::new(super::jsonb::input(&json)?)))
}

impl Program {
    pub(super) fn invoke_statement(
        &self,
        context: EvaluationContext,
        mut query: impl FnMut(parser::Select) -> Result<engine::Output>,
    ) -> Result<()> {
        let mut columns = Vec::<Column>::new();
        let mut values = Vec::new();
        for instruction in &self.instructions {
            match instruction {
                Instruction::ForRecord {
                    query: select,
                    target,
                    body,
                } => {
                    let mut output = query(*select.clone())?;
                    for col in &mut output.columns {
                        col.qualifier = Some(target.clone());
                    }
                    for mut row in output.rows {
                        context.check_timeout()?;
                        execute(body, &output.columns, &mut row, context, None)?;
                    }
                }
                Instruction::SelectInto {
                    query: select,
                    target,
                    json_field,
                } => {
                    let output = query(*select.clone())?;
                    let first = output.rows.into_iter().next();
                    if first
                        .as_ref()
                        .is_some_and(|r| r.len() != output.columns.len())
                    {
                        return Err(SqlError::new("XX000", "invalid query result descriptor"));
                    }
                    // Assignment replaces the previous tuple descriptor,
                    // including when no row was found.
                    let mut index = 0;
                    values.retain(|_| {
                        let keep = columns[index].qualifier.as_ref() != Some(target);
                        index += 1;
                        keep
                    });
                    columns.retain(|c| c.qualifier.as_ref() != Some(target));
                    if let Some(field) = json_field {
                        columns.push(Column {
                            qualifier: Some(target.clone()),
                            name: field.clone(),
                            ty: Type::Jsonb,
                        });
                        values.push(match first {
                            Some(row) => row_json(&output.columns, row)?,
                            None => Value::Null,
                        });
                    } else {
                        values.extend(
                            first.unwrap_or_else(|| vec![Value::Null; output.columns.len()]),
                        );
                        columns.extend(output.columns.into_iter().map(|mut c| {
                            c.qualifier = Some(target.clone());
                            c
                        }));
                    }
                    if columns.len() > 128
                        || values.iter().map(Value::bytes).sum::<usize>() > 1024 * 1024
                    {
                        return Err(SqlError::new(
                            "54000",
                            "trigger record storage limit exceeded",
                        ));
                    }
                }
                Instruction::Message { fmt, args, info } => {
                    emit(fmt, args, *info, &columns, &values, context)?
                }
                Instruction::Null => {}
                Instruction::Return(_) => return Ok(()),
                Instruction::Raise(text) => return Err(SqlError::new("P0001", text)),
                _ => {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported statement trigger instruction",
                    ));
                }
            }
        }
        Err(SqlError::new(
            "2F005",
            "control reached end of trigger procedure without RETURN",
        ))
    }
}

#[cfg(test)]
mod tests;
