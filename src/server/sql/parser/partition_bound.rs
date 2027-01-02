//! Parse and evaluate the constant arithmetic subset of partition bounds.
use super::*;
impl Parser<'_> {
    pub(super) fn partition_boolean(&mut self) -> Result<bool> {
        let expr = self.expr(0)?;
        expr.check_restricted(&self.tokens, true)?;
        match &expr.kind {
            ExprKind::Literal(Value::Bool(b), _) => return Ok(*b),
            ExprKind::Binary(_, a, b)
                if matches!(a.kind, ExprKind::Literal(..))
                    && matches!(b.kind, ExprKind::Literal(..)) => {}
            _ => return Err(SqlError::new("0A000", "unsupported Boolean bound")),
        }
        let bound = crate::sql::bind::bind(&expr, &[])?;
        match crate::sql::bind::evaluate(&bound, &[], &[], EvaluationContext::default())? {
            Value::Bool(b) => Ok(b),
            _ => Err(SqlError::new("42804", "expected Boolean bound")),
        }
    }
    pub(super) fn partition_integer(&mut self) -> Result<i64> {
        fn arithmetic(e: &Expr) -> bool {
            match &e.kind {
                ExprKind::Literal(Value::Integer(_), _) => true,
                ExprKind::Cast(inner, Type::Int4, ..) => {
                    matches!(&inner.kind,ExprKind::Call(name,args) if name=="to_char" && matches!(args.as_slice(),[n,format] if arithmetic(n) && matches!(format.kind,ExprKind::Literal(Value::Text(_),_))))
                        || arithmetic(inner)
                }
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
