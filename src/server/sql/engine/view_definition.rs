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

fn render(
    query: &Select,
    outputs: &[Column],
    catalog: &Catalog,
    context: BindingContext,
) -> Result<String> {
    if query.filter.is_some()
        || query.offset.is_some()
        || query.limit.is_some()
        || query.distinct
        || !query.group_by.is_empty()
        || query.having.is_some()
        || !query.unions.is_empty()
        || !query.distinct_on.is_empty()
    {
        return Err(unsupported());
    }
    let (columns, from): (&[Column], _) = match query.sources.as_slice() {
        [] => (&[], String::new()),
        [Source::Table(name, Some(alias))]
            if *alias == name.name && context.search_path.public_visible(None) =>
        {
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
    text.push(';');
    Ok(text)
}

fn expression(expr: &Expr, columns: &[Column], context: BindingContext) -> Result<String> {
    let render = |child| expression(child, columns, context);
    match &expr.kind {
        ExprKind::Attribute(_, i, _) => Ok(quote(&columns.get(*i).ok_or_else(unsupported)?.name)),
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
