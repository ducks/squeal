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
        ExprKind::Cast(inner, Type::Text, ..)
            if matches!(
                inner.kind,
                ExprKind::Column(..) | ExprKind::Literal(_, Type::Unknown)
            ) && matches!(
                bind::bind(inner, columns)?.ty,
                Type::Text | Type::Varchar(_) | Type::Unknown
            ) =>
        {
            child(inner)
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

#[test]
fn text_casts_require_direct_text_inputs() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE labels (id int, name varchar(24), added timestamptz)",
        &mut catalog,
    )
    .unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    for predicate in [
        "id::text = '1'",
        "added::text = 'today'",
        "name::varchar(1) = 'x'",
        "(id::varchar)::text = '1'",
        "($1)::text = 'x'",
        "(CURRENT_TIMESTAMP)::text = 'today'",
    ] {
        let sql = format!("CREATE UNIQUE INDEX bad ON labels (id) WHERE {predicate}");
        assert_eq!(
            run(&sql, &mut catalog).err().unwrap().code,
            "0A000",
            "{predicate}"
        );
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
}
