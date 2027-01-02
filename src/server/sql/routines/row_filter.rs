//! Direct row-returning SQL functions with one text equality.
use super::*;
use crate::sql::{
    enums,
    parser::{ExprKind, Source},
};

pub(in crate::sql) enum Operand {
    Input,
    Field(usize),
    Column(usize),
}

pub(in crate::sql) struct Filter {
    pub table: String,
    pub key: usize,
    pub operand: Operand,
}

pub(in crate::sql) fn eligible(sig: &Signature) -> bool {
    sig.setof
        && sig.outputs.is_empty()
        && matches!(sig.result, Type::Composite(_))
        && sig.args.len() == 1
        && !sig.internal
        && !sig.plpgsql
        && sig.module.is_none()
}

pub(in crate::sql) fn compile(
    def: &Definition,
    sig: &Signature,
    registry: &enums::Registry,
) -> Result<Filter> {
    let unsupported = || SqlError::new("0A000", "unsupported row-returning SQL function");
    let Statement::Select(q) =
        parser::parse_with_path(&def.body, Some(registry), crate::sql::SearchPath::Public)?
    else {
        return Err(unsupported());
    };
    let [Source::Table(table, alias)] = q.sources.as_slice() else {
        return Err(unsupported());
    };
    table.require_public_write()?;
    let [(arg_name, arg_type)] = sig.args.as_slice() else {
        return Err(unsupported());
    };
    let Some((_, oid)) = registry.base.row_types.get(&table.name) else {
        return Err(unsupported());
    };
    if sig.result != Type::Composite(*oid)
        || !matches!(q.items.as_slice(), [Item::Star(None)])
        || q.distinct
        || !q.unions.is_empty()
        || !q.memberships.is_empty()
        || q.having.is_some()
        || !q.group_by.is_empty()
        || !q.order.is_empty()
        || q.limit.is_some()
        || q.offset.is_some()
    {
        return Err(unsupported());
    }
    let Some(ExprKind::Binary(op, l, r)) = q.filter.as_ref().map(|e| &e.kind) else {
        return Err(unsupported());
    };
    if op != "=" {
        return Err(unsupported());
    }
    let qualifier = alias.as_ref().unwrap_or(&table.name);
    let column = |expr: &parser::Expr| {
        let ExprKind::Column(q, n) = &expr.kind else {
            return None;
        };
        if q.as_ref().is_some_and(|x| x != qualifier) {
            return None;
        }
        registry
            .base
            .composites
            .get(oid)?
            .iter()
            .position(|(k, t)| k == n && *t == Type::Text)
    };
    let key = column(l).ok_or_else(unsupported)?;
    let operand = if let Some(i) = column(r) {
        Operand::Column(i)
    } else {
        match (&r.kind, arg_type) {
            (ExprKind::Parameter(1, _), Type::Text) => Operand::Input,
            (ExprKind::Column(q, n), Type::Text)
                if q.as_ref().is_none_or(|x| x == &def.name) && Some(n) == arg_name.as_ref() =>
            {
                Operand::Input
            }
            (expr, Type::Composite(id)) => {
                let n = match expr {
                    ExprKind::Field(inner, n)
                        if matches!(inner.kind, ExprKind::Parameter(1, _)) =>
                    {
                        n
                    }
                    ExprKind::Field(inner, n) if matches!(&inner.kind,ExprKind::Column(Some(q),a) if q==&def.name && Some(a)==arg_name.as_ref()) => {
                        n
                    }
                    ExprKind::Column(Some(a), n)
                        if a != qualifier && Some(a) == arg_name.as_ref() =>
                    {
                        n
                    }
                    _ => return Err(unsupported()),
                };
                let slot = registry
                    .base
                    .composites
                    .get(id)
                    .and_then(|fields| fields.iter().position(|(k, t)| k == n && *t == Type::Text))
                    .ok_or_else(unsupported)?;
                Operand::Field(slot)
            }
            _ => return Err(unsupported()),
        }
    };
    Ok(Filter {
        table: table.name.clone(),
        key,
        operand,
    })
}

impl Definition {
    pub(in crate::sql) fn scalar_lookup(&self) -> Result<Option<parser::Select>> {
        let Some(sig) = &self.sql else {
            return Ok(None);
        };
        if sig.setof
            || sig.module.is_some()
            || sig.internal
            || sig.plpgsql
            || sig.procedure
            || sig.return_body
            || !sig.outputs.is_empty()
            || sig.result != Type::Text
            || sig.types() != [Type::Text]
        {
            return Ok(None);
        }
        let Ok(Statement::Select(mut query)) =
            parser::parse_with_path(&self.body, None, crate::sql::SearchPath::Public)
        else {
            return Ok(None);
        };
        let [Source::Table(table, _)] = query.sources.as_mut_slice() else {
            return Ok(None);
        };
        let Some(ExprKind::Binary(op, l, r)) = query.filter.as_ref().map(|e| &e.kind) else {
            return Ok(None);
        };
        if !matches!(
            query.items.as_slice(),
            [Item::Expr(
                parser::Expr {
                    kind: ExprKind::Column(..),
                    ..
                },
                _
            )]
        ) || query.distinct
            || !query.unions.is_empty()
            || !query.memberships.is_empty()
            || query.having.is_some()
            || !query.group_by.is_empty()
            || !query.order.is_empty()
            || query.limit.is_some()
            || query.offset.is_some()
            || op != "="
            || !matches!(l.kind, ExprKind::Column(..))
            || !matches!(r.kind, ExprKind::Parameter(1, _))
        {
            return Ok(None);
        }
        table.require_public_write()?;
        table.schema = Some("public".into());
        Ok(Some(query))
    }
}
