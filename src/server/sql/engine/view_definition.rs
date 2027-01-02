use super::*;
use crate::sql::{
    discovery::Kind as Scalar,
    parser::ExprKind,
    regclass::{input_with_path, quote},
};

fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported view definition for pretty printing")
}

pub(super) fn bind(args: &[Expr], catalog: &Catalog, context: BindingContext) -> Result<Bound> {
    let [name, pretty] = args else {
        return Err(unsupported());
    };
    if !matches!(pretty.kind, ExprKind::Literal(Value::Bool(true), _)) {
        return Err(unsupported());
    }
    let oid = match &name.kind {
        ExprKind::Literal(Value::Text(name), Type::Unknown | Type::Text) => {
            input_with_path(name, Some(&catalog.relation_names()), context.search_path)?
        }
        ExprKind::Literal(Value::Relation(oid), _) => *oid,
        ExprKind::Cast(_, Type::Oid, ..) | ExprKind::Literal(_, Type::Oid) => {
            let bound = bind::bind_with_context(name, &[], context)?;
            let Kind::Literal(Value::Integer(oid)) = bound.kind else {
                return Err(unsupported());
            };
            u32::try_from(oid).map_err(|_| unsupported())?
        }
        _ => return Err(unsupported()),
    };
    let mut result = Value::Null;
    if let Some(def) = catalog
        .relation_oids
        .iter()
        .find(|(_, id)| **id == oid)
        .and_then(|(name, _)| catalog.views.get(name))
    {
        let stored = view_query::StoredQuery::decode(def.as_bytes())?;
        let query = stored.resolved_query(catalog)?;
        result = Value::Text(render(&query, stored.columns(), catalog, context)?);
    }
    Ok(Bound {
        kind: Kind::Literal(result),
        ty: Type::Text,
        label: "pg_get_viewdef".into(),
    })
}

pub(super) fn render(
    query: &Select,
    outputs: &[Column],
    catalog: &Catalog,
    context: BindingContext,
) -> Result<String> {
    if query.distinct
        || !query.group_by.is_empty()
        || query.having.is_some()
        || !query.unions.is_empty()
        || !query.distinct_on.is_empty()
    {
        return Err(unsupported());
    }
    let (columns, from): (&[Column], _) = match query.sources.as_slice() {
        [] => (&[], String::new()),
        // Attribute slots are unambiguous in a single-source projection.
        // Use the relation's current name even after an identity-preserving rename.
        [Source::Sample(name, Some(_), method, args)]
            if context.search_path.public_visible(None) =>
        {
            let table = catalog.tables.get(&name.name).ok_or_else(unsupported)?;
            let mut from = format!(
                "\n   FROM {} TABLESAMPLE {} ({})",
                quote(&name.name),
                method.name(),
                expression(args.first().ok_or_else(unsupported)?, &[], context)?
            );
            if let Some(seed) = args.get(1) {
                from.push_str(&format!(
                    " REPEATABLE ({})",
                    expression(seed, &[], context)?
                ));
            }
            (&table.columns, from)
        }
        [Source::Table(name, Some(_))] if context.search_path.public_visible(None) => {
            let table = catalog.tables.get(&name.name).ok_or_else(unsupported)?;
            (&table.columns, format!("\n   FROM {}", quote(&name.name)))
        }
        _ => return Err(unsupported()),
    };
    let mut fields = Vec::new();
    for (item, output) in query.items.iter().zip(outputs) {
        let Item::Expr(expr, _) = item else {
            return Err(unsupported());
        };
        let mut text = expression(expr, columns, context)?;
        let natural = match &expr.kind {
            ExprKind::Attribute(_, index, _) => &columns[*index].name,
            ExprKind::Call(func, _) => func.as_str(),
            ExprKind::AtZone(_) => "timezone",
            _ => "?column?",
        };
        if natural != output.name {
            text.push_str(" AS ");
            text.push_str(&quote(&output.name));
        }
        fields.push(text);
    }
    let mut text = format!(" SELECT {}{from}", fields.join(",\n    "));
    if let Some(filter) = &query.filter {
        let ExprKind::Binary(op, left, right) = &filter.kind else {
            return Err(unsupported());
        };
        if !matches!(op.as_str(), "=" | "<>" | "<" | "<=" | ">" | ">=") {
            return Err(unsupported());
        }
        text.push_str(&format!(
            "\n  WHERE {} {op} {}",
            expression(left, columns, context)?,
            expression(right, columns, context)?
        ));
    }
    let mut keys = Vec::new();
    for (expr, desc) in &query.order {
        let mut key = match expr.kind {
            ExprKind::Literal(Value::Integer(n), Type::Int4) if n > 0 => {
                let Some(Item::Expr(target, _)) = query.items.get(n as usize - 1) else {
                    return Err(unsupported());
                };
                expression(target, columns, context)?
            }
            _ => expression(expr, columns, context)?,
        };
        if *desc {
            key.push_str(" DESC");
        }
        keys.push(key);
    }
    if !keys.is_empty() {
        text.push_str("\n  ORDER BY ");
        text.push_str(&keys.join(", "));
    }
    if let Some(offset) = &query.offset {
        text.push_str(&format!(
            "\n OFFSET {}",
            expression(offset, columns, context)?
        ));
    }
    if let Some(limit) = &query.limit {
        if query.with_ties {
            text.push_str(&format!(
                "\n FETCH FIRST ({}) ROWS WITH TIES",
                expression(limit, columns, context)?
            ));
        } else if matches!(limit.kind, ExprKind::Literal(Value::Null, _)) {
            text.push_str("\n LIMIT ALL");
        } else {
            text.push_str(&format!(
                "\n LIMIT {}",
                expression(limit, columns, context)?
            ));
        }
    }
    text.push(';');
    Ok(text)
}

fn expression(expr: &Expr, columns: &[Column], context: BindingContext) -> Result<String> {
    let render = |child: &Expr| expression(child, columns, context);
    match &expr.kind {
        ExprKind::Literal(Value::Integer(n), Type::Int4) => Ok(n.to_string()),
        ExprKind::Binary(op, left, right) if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
            let operand = |arg: &Expr, peer: &Expr| {
                if matches!(arg.kind, ExprKind::Literal(Value::Null, Type::Unknown))
                    && matches!(peer.kind, ExprKind::Literal(Value::Integer(_), Type::Int4))
                {
                    Ok("NULL::integer".to_string())
                } else {
                    render(arg)
                }
            };
            Ok(format!(
                "({} {op} {})",
                operand(left, right)?,
                operand(right, left)?
            ))
        }
        ExprKind::Attribute(_, i, _) => Ok(quote(&columns.get(*i).ok_or_else(unsupported)?.name)),
        ExprKind::Cast(arg, ty, ..)
            if ty.is_numeric()
                || matches!(ty, Type::Int2 | Type::Int4 | Type::Int8)
                || ty.base_type() == Type::Scalar(Scalar::Bpchar) =>
        {
            let text = render(arg)?;
            if let ExprKind::Attribute(_, i, _) = arg.kind {
                if columns
                    .get(i)
                    .is_some_and(|col| col.ty == *ty && ty.typmod() < 0)
                {
                    return Ok(text);
                }
            }
            let target = crate::sql::column_functions::format_type(
                ty.oid() as u32,
                Some(ty.typmod()),
                context.evaluation(),
            )?;
            Ok(format!("{text}::{target}"))
        }
        ExprKind::Call(name, args) if matches!(name.as_str(), "timezone" | "current_setting") => {
            let values = args.iter().map(render).collect::<Result<Vec<_>>>()?;
            Ok(format!("{name}({})", values.join(", ")))
        }
        ExprKind::AtZone(args) => match args.as_slice() {
            [v] => Ok(format!("({} AT LOCAL)", render(v)?)),
            [v, z] => Ok(format!("({} AT TIME ZONE {})", render(v)?, render(z)?)),
            _ => Err(unsupported()),
        },
        ExprKind::Literal(value @ (Value::Timestamp(_) | Value::Timestamptz(_)), ty) => {
            timestamp_literal(value, *ty, context.evaluation())
        }
        ExprKind::Literal(Value::Text(value), Type::Text | Type::Unknown) => {
            Ok(format!("'{}'::text", value.replace(char::from(39), "''")))
        }
        ExprKind::Literal(Value::Scalar(Scalar::Interval, value), _) => {
            let value = if context.verbose_interval {
                crate::sql::clock_types::verbose_zone_interval(value)?
            } else {
                value.clone()
            };
            Ok(format!("'{value}'::interval"))
        }
        _ => Err(unsupported()),
    }
}

pub(super) fn timestamp_literal(
    value: &Value,
    ty: Type,
    context: EvaluationContext,
) -> Result<String> {
    let value = value.wire_with_context(context).ok_or_else(unsupported)?;
    let ty = match ty {
        Type::Timestamp(Some(p)) => format!("timestamp({p}) without time zone"),
        Type::Timestamptz(Some(p)) => format!("timestamp({p}) with time zone"),
        _ => ty.display_name().into(),
    };
    Ok(format!("'{}'::{ty}", value.replace('\'', "''")))
}
