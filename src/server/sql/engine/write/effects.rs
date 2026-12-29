use super::*;
use crate::sql::functions::Function;

pub(super) type Allocator<'a> = dyn FnMut(&mut Catalog, u64) -> Result<Value> + 'a;

pub(super) fn has_effect(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Nextval(_) => true,
        Kind::Cast(inner, _) | Kind::UnaryPlus(inner) | Kind::UnaryMinus(inner) => {
            has_effect(inner)
        }
        _ => false,
    }
}

fn supported(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Nextval(_)
        | Kind::TransactionTimestamp(_)
        | Kind::Random
        | Kind::ClockTimestamp
        | Kind::RandomUuid(_)
        | Kind::Literal(_)
        | Kind::Parameter(_) => true,
        Kind::Cast(inner, _) | Kind::UnaryPlus(inner) | Kind::UnaryMinus(inner) => {
            !parameter(inner) && supported(inner)
        }
        Kind::Identifier(Function::Repeat, args, _) => {
            args.iter().all(|arg| !has_effect(arg) && supported(arg))
        }
        _ => false,
    }
}

fn parameter(expr: &Bound) -> bool {
    match &expr.kind {
        Kind::Parameter(_) => true,
        Kind::Cast(inner, _) | Kind::UnaryPlus(inner) | Kind::UnaryMinus(inner) => parameter(inner),
        _ => false,
    }
}

pub(super) fn preflight(
    rows: &[Vec<Bound>],
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<()> {
    if !rows.iter().flatten().any(has_effect) {
        return Ok(());
    }
    if !rows.iter().flatten().all(supported) {
        return Err(SqlError::new(
            "0A000",
            "INSERT using sequence defaults supports literal cast/unary expressions, repeat and direct typed parameters only",
        ));
    }
    for expr in rows.iter().flatten() {
        immutable_prefix(expr, parameters, context)?;
    }
    Ok(())
}

fn immutable_prefix(
    expr: &Bound,
    parameters: &[Value],
    context: EvaluationContext,
) -> Result<bool> {
    let immutable = match &expr.kind {
        Kind::Nextval(_) => false,
        Kind::Identifier(Function::Repeat, args, _) => {
            let mut immutable = true;
            for arg in args {
                immutable &= immutable_prefix(arg, parameters, context)?;
            }
            immutable
        }
        Kind::Literal(_) | Kind::Parameter(_) => true,
        Kind::Cast(inner, _) => {
            immutable_prefix(inner, parameters, context)?
                && !defaults::stable_cast(inner.ty, expr.ty)
        }
        Kind::UnaryPlus(inner) | Kind::UnaryMinus(inner) => {
            immutable_prefix(inner, parameters, context)?
        }
        _ => false,
    };
    if immutable {
        bind::evaluate(expr, &[], parameters, context)?;
    }
    Ok(immutable)
}

pub(super) fn evaluate(
    expr: &Bound,
    catalog: &mut Catalog,
    parameters: &[Value],
    context: EvaluationContext,
    allocate: &mut Allocator<'_>,
) -> Result<Value> {
    if !has_effect(expr) {
        return bind::evaluate(expr, &[], parameters, context);
    }
    match &expr.kind {
        Kind::Nextval(id) => allocate(catalog, *id),
        Kind::Cast(inner, explicit) => cast_context(
            evaluate(inner, catalog, parameters, context, allocate)?,
            inner.ty,
            expr.ty,
            *explicit,
            context,
        ),
        Kind::UnaryPlus(inner) => evaluate(inner, catalog, parameters, context, allocate),
        Kind::UnaryMinus(inner) => {
            let value = evaluate(inner, catalog, parameters, context, allocate)?;
            bind::evaluate(
                &Bound {
                    kind: Kind::UnaryMinus(Box::new(Bound {
                        kind: Kind::Literal(value),
                        ty: inner.ty,
                        label: String::new(),
                    })),
                    ty: expr.ty,
                    label: String::new(),
                },
                &[],
                parameters,
                context,
            )
        }
        _ => Err(SqlError::new(
            "XX000",
            "invalid effectful INSERT expression",
        )),
    }
}
