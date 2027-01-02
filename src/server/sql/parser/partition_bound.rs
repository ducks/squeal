//! Parse and evaluate the constant arithmetic subset of partition bounds.
use super::*;
impl Parser<'_> {
    pub(super) fn partition_integer(&mut self) -> Result<i64> {
        fn arithmetic(e: &Expr) -> bool {
            match &e.kind {
                ExprKind::Literal(Value::Integer(_), _) => true,
                ExprKind::UnaryMinus(arg) | ExprKind::UnaryPlus(arg) => arithmetic(arg),
                ExprKind::Binary(op, a, b)
                    if matches!(op.as_str(), "+" | "-" | "*" | "/" | "%") =>
                {
                    arithmetic(a) && arithmetic(b)
                }
                _ => false,
            }
        }
        let outer = self.memberships.replace(Vec::new());
        let expr = self.expr(0)?;
        self.memberships = outer;
        expr.check_restricted(&self.tokens, true)?;
        if !arithmetic(&expr) {
            return Err(SqlError::new(
                "0A000",
                "unsupported partition bound expression",
            ));
        }
        let bound = crate::sql::bind::bind(&expr, &[])?;
        match crate::sql::bind::evaluate(&bound, &[], &[], EvaluationContext::default())? {
            Value::Integer(n) => Ok(n),
            _ => Err(SqlError::new("42804", "expected integer partition bound")),
        }
    }
}
