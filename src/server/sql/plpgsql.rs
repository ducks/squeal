use super::bind::{self, Column};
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
    Return(Action),
    Raise(String),
    Notice(String, Vec<Expr>),
    Repack(Expr),
    Null,
    Block(Vec<Instruction>),
    If {
        branches: Vec<(Expr, Vec<Instruction>)>,
        otherwise: Vec<Instruction>,
    },
}

#[derive(Clone, Debug)]
pub(super) struct Program {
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
        self.invoke_event(columns, row, context, "INSERT", false)
    }

    pub(super) fn invoke_event(
        &self,
        columns: &[Column],
        row: &[Value],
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
        execute(&self.instructions, &columns, &values, context)?.ok_or_else(|| {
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
        ExprKind::Column(None, name) if matches!(name.as_str(), "tg_op" | "tg_when") => Ok(()),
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
                "and" | "or" | "=" | "<>" | "!=" | "<" | ">" | "<=" | ">="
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

fn execute(
    instructions: &[Instruction],
    columns: &[Column],
    row: &[Value],
    context: EvaluationContext<'_>,
) -> Result<Option<Action>> {
    for instruction in instructions {
        let action = match instruction {
            Instruction::Return(action) => Some(*action),
            Instruction::Raise(message) => return Err(SqlError::new("P0001", message)),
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
                let width = columns.len() - 2;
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
            Instruction::Notice(fmt, args) => {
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
                context
                    .txid
                    .ok_or_else(|| SqlError::new("0A000", "routine notices require a session"))?
                    .notice(&message)?;
                None
            }
            Instruction::Null => None,
            Instruction::Block(nested) => execute(nested, columns, row, context)?,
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
                execute(selected, columns, row, context)?
            }
        };
        if action.is_some() {
            return Ok(action);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
