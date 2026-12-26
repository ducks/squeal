use super::super::parser::{self, ExprKind};
use super::*;

pub(super) struct Predicate(Option<Bound>);

impl Predicate {
    pub(super) fn compile(sql: Option<&str>, columns: &[Column]) -> Result<Self> {
        let Some(sql) = sql else {
            return Ok(Self(None));
        };
        if sql.is_empty() || sql.len() > 8192 || sql.contains('\0') {
            return Err(limit("invalid or oversized index predicate"));
        }
        let expr = parser::stored_expression(sql)?;
        supported(&expr, columns, 0)?;
        let predicate = bind::boolean_expr(bind::bind(&expr, columns)?)?;
        Ok(Self(Some(predicate)))
    }

    pub(super) fn matches(&self, row: &[Value]) -> Result<bool> {
        let Some(predicate) = &self.0 else {
            return Ok(true);
        };
        Ok(bind::evaluate(predicate, row, &[], EvaluationContext::default())? == Value::Bool(true))
    }
}

fn supported(expr: &Expr, columns: &[Column], depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(limit("index predicate depth limit exceeded"));
    }
    let child = |e: &Expr| supported(e, columns, depth + 1);
    match &expr.kind {
        ExprKind::Literal(..) => Ok(()),
        ExprKind::Column(..)
            if matches!(
                bind::bind(expr, columns)?.ty,
                Type::Bool | Type::Int2 | Type::Int4 | Type::Int8 | Type::Text | Type::Varchar(_)
            ) =>
        {
            Ok(())
        }
        ExprKind::Is(inner, _, _, true) if matches!(inner.kind, ExprKind::Column(..)) => Ok(()),
        ExprKind::Is(inner, ..)
        | ExprKind::Not(inner)
        | ExprKind::UnaryMinus(inner)
        | ExprKind::UnaryPlus(inner) => child(inner),
        ExprKind::Binary(op, left, right) | ExprKind::ScalarArray(op, left, right, _)
            if matches!(
                op.as_str(),
                "and" | "or" | "=" | "<>" | "!=" | "<" | ">" | "<=" | ">="
            ) =>
        {
            child(left)?;
            child(right)
        }
        ExprKind::Coalesce(args) | ExprKind::Array(args, _) => args.iter().try_for_each(child),
        ExprKind::CurrentTimestamp(_) => Err(SqlError::new(
            "42P17",
            "index predicates require immutable expressions",
        )),
        _ => Err(SqlError::new("0A000", "unsupported index predicate")),
    }
}
