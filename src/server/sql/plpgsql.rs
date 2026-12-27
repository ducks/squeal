use super::bind::{self, Column};
use super::parser::{self, Expr, ExprKind};
use super::types::*;

pub(super) const MAX_BODY_BYTES: usize = 64 * 1024;
pub(super) const MAX_DEPTH: usize = 32;
pub(super) const MAX_STATEMENTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Keep,
    Skip,
}

#[derive(Clone, Debug)]
pub(super) enum Instruction {
    Return(Action),
    Raise(String),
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

    pub(super) fn invoke(
        &self,
        columns: &[Column],
        row: &[Value],
        context: EvaluationContext<'_>,
    ) -> Result<Action> {
        if columns.len() != row.len() || columns.len() > 128 {
            return Err(SqlError::new("XX000", "invalid trigger row descriptor"));
        }
        let columns: Vec<_> = columns
            .iter()
            .map(|column| Column {
                qualifier: Some("new".into()),
                name: column.name.clone(),
                ty: column.ty,
            })
            .collect();
        execute(&self.instructions, &columns, row, context)?.ok_or_else(|| {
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
        ExprKind::Column(Some(qualifier), _) if qualifier == "new" => Ok(()),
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
