use super::*;

// Only context-independent scalar operations are eligible. Parameters, columns,
// user functions and volatile expressions remain in the execution plan.
fn constant(expr: &Bound) -> bool {
    if !matches!(
        expr.ty,
        Type::Int2 | Type::Int4 | Type::Int8 | Type::Bool | Type::Text
    ) {
        return false;
    }
    match &expr.kind {
        Kind::Literal(_) => true,
        Kind::UnaryMinus(a) | Kind::Not(a) | Kind::Is(a, ..) => constant(a),
        Kind::NullIf(a, b) => constant(a) && constant(b),
        Kind::Binary(op, a, b)
            if matches!(
                op.as_str(),
                "+" | "-" | "*" | "/" | "%" | "=" | "<>" | "<" | ">" | "<=" | ">="
            ) =>
        {
            constant(a) && constant(b)
        }
        _ => false,
    }
}

fn value(expr: &Bound) -> Result<Option<Value>> {
    constant(expr)
        .then(|| bind::evaluate(expr, &[], &[], EvaluationContext::default()))
        .transpose()
}

fn fold_result(expr: &mut Bound) -> Result<()> {
    if let Kind::Case(branches, fallback, test) = &mut expr.kind {
        let operand = match test {
            Some(test) => value(test)?,
            None => Some(Value::Bool(true)),
        };
        for (condition, result) in branches {
            let right = value(condition)?;
            if let (Some(a), Some(b)) = (&operand, right) {
                if a == &Value::Null || *a != b {
                    continue;
                }
                return fold_result(result);
            }
            // A row-dependent WHEN can still reach this constant expression.
            fold_result(result)?;
        }
        return fold_result(fallback);
    }
    if let Some(v) = value(expr)? {
        expr.kind = Kind::Literal(v);
    }
    Ok(())
}

fn literal_argument(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Literal(_) => true,
        Kind::UnaryMinus(value) => matches!(value.kind, Kind::Literal(_)),
        _ => false,
    }
}

impl PreparedSelect<'_> {
    pub(in crate::sql) fn fold_cases(&mut self) -> Result<()> {
        for expr in &mut self.projections {
            // Evaluate immutable top-level patterns before RowDescription.
            // Keep parameterized and conditional calls for execution.
            use crate::sql::functions::Function;
            let args = match &expr.kind {
                Kind::Case(..) => {
                    fold_result(expr)?;
                    continue;
                }
                Kind::Similar(args)
                | Kind::BinaryString(
                    Function::Substr
                    | Function::Overlay
                    | Function::Ascii
                    | Function::UniStr
                    | Function::Translate
                    | Function::Lpad
                    | Function::Rpad
                    | Function::SplitPart
                    | Function::Chr
                    | Function::RegexpMatch
                    | Function::RegexpSplitToArray
                    | Function::RegexpCount
                    | Function::RegexpInstr
                    | Function::RegexpLike
                    | Function::RegexpSubstr,
                    args,
                ) => args,
                // The binder supplies default flags for regexp_replace.
                // The shorter forms are POSIX substring and plain replace.
                Kind::Replace(args) if args.len() >= 4 => args,
                _ => continue,
            };
            if args.iter().all(literal_argument) {
                let value = bind::evaluate(expr, &[], &[], EvaluationContext::default())?;
                expr.kind = Kind::Literal(value);
            }
        }
        Ok(())
    }
}

pub(super) fn empty(query: &PreparedSelect<'_>) -> Result<bool> {
    let Some(filter) = &query.filter else {
        return Ok(false);
    };
    if query.count.is_some()
        || query.offset.is_some()
        || !query.aggregates.is_empty()
        || query.having.is_some()
        || !query.group_by.is_empty()
        || !matches!(
            query.plans.as_slice(),
            [SourcePlan {
                kind: SourceKind::Table(..),
                ..
            }]
        )
    {
        return Ok(false);
    }
    Ok(matches!(
        value(filter)?,
        Some(Value::Bool(false) | Value::Null)
    ))
}
