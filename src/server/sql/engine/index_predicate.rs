use super::super::parser::{self, ExprKind};
use super::*;

pub(super) struct Predicate(Option<Bound>);

impl Predicate {
    pub(super) fn compile(sql: Option<&str>, columns: &[Column]) -> Result<Self> {
        let Some(sql) = sql else {
            return Ok(Self(None));
        };
        let predicate = bind::boolean_expr(compile(sql, columns, Default::default(), false)?)?;
        Ok(Self(Some(predicate)))
    }

    pub(super) fn implied_by(&self, inference: Option<&Bound>) -> bool {
        self.0
            .as_ref()
            .is_none_or(|stored| inference.is_some_and(|filter| implies(filter, stored)))
    }

    pub(super) fn guarantees(&self, term: &Bound) -> bool {
        self.0.as_ref().is_some_and(|stored| implies(stored, term))
    }

    pub(super) fn matches(&self, row: &[Value]) -> Result<bool> {
        let Some(predicate) = &self.0 else {
            return Ok(true);
        };
        Ok(bind::evaluate(predicate, row, &[], EvaluationContext::default())? == Value::Bool(true))
    }
}

// A conjunction implies each of its terms. For a compound
// index predicate all required terms must follow from the filter.
fn implies(filter: &Bound, stored: &Bound) -> bool {
    if filter == stored {
        return true;
    }
    if let bind::Kind::Binary(op, a, b) = &stored.kind
        && op == "and"
    {
        return implies(filter, a) && implies(filter, b);
    }
    if let bind::Kind::Binary(op, a, b) = &filter.kind
        && op == "and"
    {
        return implies(a, stored) || implies(b, stored);
    }
    if let bind::Kind::Binary(op, a, b) = &filter.kind
        && op == "or"
    {
        return implies(a, stored) && implies(b, stored);
    }
    if let bind::Kind::Binary(op, a, b) = &stored.kind
        && op == "or"
    {
        return implies(filter, a) || implies(filter, b);
    }
    if let (Some((left, op, n)), Some((right, required, k))) =
        (name_comparison(filter), name_comparison(stored))
    {
        return left == right && stronger(op, required, n, k);
    }
    let Some((left, op, n)) = integer_comparison(filter) else {
        return false;
    };
    let Some((right, required, k)) = integer_comparison(stored) else {
        return false;
    };
    left == right && stronger(op, required, n, k)
}

fn name_comparison(expr: &Bound) -> Option<(&Bound, &str, &str)> {
    let bind::Kind::Binary(op, left, right) = &expr.kind else {
        return None;
    };
    let bind::Kind::Literal(Value::Text(s)) = &right.kind else {
        return None;
    };
    (left.ty == Type::Name && right.ty == Type::Name).then_some((left, op, s))
}

fn stronger<T: Ord>(op: &str, required: &str, n: T, k: T) -> bool {
    match (op, required) {
        (">", ">") | (">" | ">=" | "=", ">=") => n >= k,
        (">=" | "=", ">") => n > k,
        ("<", "<") | ("<" | "<=" | "=", "<=") => n <= k,
        ("<=" | "=", "<") => n < k,
        _ => false,
    }
}

fn integer_comparison(expr: &Bound) -> Option<(&Bound, &str, i64)> {
    let bind::Kind::Binary(op, left, right) = &expr.kind else {
        return None;
    };
    let integer = |ty| matches!(ty, Type::Int2 | Type::Int4 | Type::Int8);
    if !integer(left.ty) || !integer(right.ty) {
        return None;
    }
    let mut value = right.as_ref();
    while let bind::Kind::Cast(inner, _) = &value.kind {
        if !matches!(
            (inner.ty, value.ty),
            (Type::Int2, Type::Int4 | Type::Int8) | (Type::Int4, Type::Int8)
        ) {
            return None;
        }
        value = inner;
    }
    let bind::Kind::Literal(Value::Integer(n)) = value.kind else {
        return None;
    };
    Some((left, op, n))
}

pub(super) fn check_system_key(
    kind: &parser::IndexKind,
    position: usize,
    name: &str,
) -> Result<()> {
    // Default operator class lookup precedes rejection of system keys.
    if let parser::IndexKind::Ordinary { classes, order, .. }
    | parser::IndexKind::Unique { classes, order, .. } = kind
        && position < order.len()
        && !classes.iter().any(|c| c.position == position)
        && matches!(name, "xmin" | "xmax" | "cmin" | "cmax")
    {
        let ty = if name.starts_with('x') { "xid" } else { "cid" };
        return Err(SqlError::new("42704", format!(r#"data type {ty} has no default operator class for access method "btree""#))
            .hint("You must specify an operator class for the index or define a default operator class for the data type."));
    }
    check_column(name)
}

fn check_column(name: &str) -> Result<()> {
    if inheritance::system_column(name) {
        return Err(SqlError::new(
            "0A000",
            "index creation on system columns is not supported",
        ));
    }
    Ok(())
}

fn compile(sql: &str, columns: &[Column], context: BindingContext, key: bool) -> Result<Bound> {
    if sql.is_empty() || sql.len() > 8192 || sql.contains('\0') {
        return Err(limit("invalid or oversized index expression"));
    }
    let mut expr = parser::stored_expression(sql)?;
    view_query::expressions(&mut expr, &mut |part| {
        if let ExprKind::Column(_, name) = &part.kind {
            check_column(name)?;
        }
        Ok(())
    })?;
    if key {
        match &expr.kind {
            ExprKind::Row(_) => {
                let bound = bind::bind_with_context(&expr, columns, context)?;
                return Err(SqlError::new(
                    "42P16",
                    format!(
                        "column \"{}\" has pseudo-type {}",
                        bound.label,
                        bound.ty.name()
                    ),
                ));
            }
            ExprKind::Binary(op, left, right)
                if op == "||"
                    && matches!(left.kind, ExprKind::Column(..))
                    && matches!(right.kind, ExprKind::Column(..))
                    && bind::bind(left, columns)?.ty == Type::Text
                    && bind::bind(right, columns)?.ty == Type::Text =>
            {
                return bind::bind_with_context(&expr, columns, context);
            }
            _ => {}
        }
    }
    supported(&expr, columns, 0, context)?;
    bind::bind_with_context(&expr, columns, context)
}

pub(super) fn key(
    sql: &str,
    columns: &[Column],
    enums: Option<&crate::sql::enums::Registry>,
) -> Result<Bound> {
    let bound = compile(
        sql,
        columns,
        BindingContext {
            enums,
            ..Default::default()
        },
        true,
    )?;
    if !matches!(
        bound.ty,
        Type::Bool | Type::Text | Type::Int2 | Type::Int4 | Type::Int8
    ) && !(bound.ty.is_numeric() && matches!(bound.kind, Kind::Field(..)))
    {
        return Err(SqlError::new("0A000", "unsupported index expression type"));
    }
    Ok(bound)
}

fn supported(expr: &Expr, columns: &[Column], depth: usize, context: BindingContext) -> Result<()> {
    if depth > 64 {
        return Err(limit("index predicate depth limit exceeded"));
    }
    let child = |e: &Expr| supported(e, columns, depth + 1, context);
    match &expr.kind {
        ExprKind::Literal(..) => Ok(()),
        ExprKind::Field(inner, _)
            if matches!(inner.kind, ExprKind::Column(..))
                && matches!(bind::bind(inner, columns)?.ty, Type::Composite(_))
                && matches!(
                    bind::bind_with_context(expr, columns, context)?
                        .ty
                        .numeric_base(),
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Bool | Type::Numeric
                ) =>
        {
            Ok(())
        }
        ExprKind::Column(..)
            if matches!(
                bind::bind(expr, columns)?.ty,
                Type::Bool
                    | Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Name
                    | Type::Text
                    | Type::Varchar(_)
            ) =>
        {
            Ok(())
        }
        ExprKind::Call(name, args) if name == "bit_length" && args.len() == 1 => child(&args[0]),
        ExprKind::Call(name, args) if name == "char_length" => match args.as_slice() {
            [arg]
                if matches!(arg.kind, ExprKind::Column(..))
                    && matches!(bind::bind(arg, columns)?.ty, Type::Text | Type::Varchar(_)) =>
            {
                child(arg)
            }
            _ => Err(SqlError::new(
                "0A000",
                "char_length index predicates require a text or varchar column",
            )),
        },
        ExprKind::Call(name, args) if name == "\0collate_c" && args.len() == 1 => child(&args[0]),
        ExprKind::Cast(inner, Type::Text, ..)
            if matches!(
                inner.kind,
                ExprKind::Column(..) | ExprKind::Literal(_, Type::Unknown | Type::Int4)
            ) && matches!(
                bind::bind(inner, columns)?.ty,
                Type::Text | Type::Varchar(_) | Type::Unknown | Type::Int4 | Type::Bool
            ) =>
        {
            child(inner)
        }
        ExprKind::Call(name, args) if name == "left" => {
            if let [column, count] = args.as_slice() {
                if matches!(column.kind, ExprKind::Column(None, _))
                    && matches!(
                        bind::bind(column, columns)?.ty,
                        Type::Text | Type::Varchar(_)
                    )
                    && matches!(count.kind, ExprKind::Literal(Value::Integer(_), Type::Int4))
                {
                    return Ok(());
                }
            }
            Err(SqlError::new(
                "0A000",
                "left index expressions require a text column and an integer literal",
            ))
        }
        ExprKind::Binary(op, left, right)
            if matches!(op.as_str(), "+" | "%")
                && matches!(
                    bind::bind_with_context(expr, columns, context)?.ty,
                    Type::Int2 | Type::Int4 | Type::Int8
                ) =>
        {
            child(left)?;
            child(right)
        }
        ExprKind::Binary(op, left, right) if op == "->>" => {
            let input = match &left.kind {
                ExprKind::Cast(inner, Type::Jsonb, ..)
                    if matches!(inner.kind, ExprKind::Column(..))
                        && matches!(
                            bind::bind(inner, columns)?.ty,
                            Type::Jsonb | Type::Text | Type::Varchar(_)
                        ) =>
                {
                    true
                }
                ExprKind::Column(..) => bind::bind(left, columns)?.ty == Type::Jsonb,
                _ => false,
            };
            let field = match &right.kind {
                ExprKind::Cast(inner, Type::Text, ..) => &inner.kind,
                other => other,
            };
            if input && matches!(field, ExprKind::Literal(Value::Text(_), Type::Unknown)) {
                Ok(())
            } else {
                Err(SqlError::new(
                    "0A000",
                    "JSONB index expressions require a column and a literal field name",
                ))
            }
        }
        ExprKind::Is(inner, _, _, true) if matches!(inner.kind, ExprKind::Column(..)) => Ok(()),
        ExprKind::Is(inner, ..)
        | ExprKind::Not(inner)
        | ExprKind::UnaryMinus(inner)
        | ExprKind::UnaryPlus(inner) => child(inner),
        ExprKind::Binary(op, left, right) | ExprKind::ScalarArray(op, left, right, _)
            if matches!(
                op.as_str(),
                "and" | "or" | "~~" | "=" | "<>" | "!=" | "<" | ">" | "<=" | ">="
            ) =>
        {
            child(left)?;
            child(right)
        }
        ExprKind::Coalesce(args) | ExprKind::Array(args, _) => args.iter().try_for_each(child),
        ExprKind::Call(name, _) if name == "current_schemas" => Err(SqlError::new(
            "42P17",
            "index predicates require immutable expressions",
        )),
        ExprKind::CurrentTimestamp(_) => Err(SqlError::new(
            "42P17",
            "index predicates require immutable expressions",
        )),
        _ => Err(SqlError::new("0A000", "unsupported index predicate")),
    }
}

#[test]
fn text_casts_require_direct_immutable_inputs() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run(
        "CREATE TABLE labels (id int, name varchar(24), added timestamptz)",
        &mut catalog,
    )
    .unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    for predicate in [
        "(id+1)::text = '1'",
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

#[test]
fn char_length_predicates_require_direct_text_columns() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE fields (id int, value text)", &mut catalog).unwrap();
    let before = serde_json::to_vec(&catalog).unwrap();
    for argument in ["id", "value::text", "'constant'", "left(value,2)", "$1"] {
        let sql = format!("CREATE INDEX bad ON fields (id) WHERE char_length({argument}) < 400");
        assert_eq!(
            run(&sql, &mut catalog).err().unwrap().code,
            "0A000",
            "{sql}"
        );
        assert_eq!(serde_json::to_vec(&catalog).unwrap(), before);
    }
}
