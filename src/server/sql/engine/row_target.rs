//! Attribute projections of row-returning SQL functions.
use super::*;
use crate::sql::{
    parser::{ExprKind, TableFunction},
    routines::row_filter,
};

pub(super) fn expand<'a>(
    query: &mut Select,
    columns: &mut Vec<Column>,
    plans: &mut Vec<SourcePlan<'a>>,
    catalog: &'a Catalog,
    context: BindingContext,
    aliases: &BTreeMap<String, String>,
) -> Result<()> {
    if !context.search_path.public_visible(None) {
        return Ok(());
    }
    let mut projected = false;
    for item in &mut query.items {
        let Item::Expr(expr, _) = item else { continue };
        normalize(expr, columns, aliases, catalog, 0)?;
        let (field, inner) = match &expr.kind {
            ExprKind::Field(inner, field) => (field, inner.as_ref()),
            ExprKind::Call(field, args) if args.len() == 1 => (field, &args[0]),
            _ => continue,
        };
        let ExprKind::Call(name, args) = &inner.kind else {
            continue;
        };
        if args.len() != 1
            || !catalog
                .routines
                .named("public", name)
                .any(|(_, d)| d.sql.as_ref().is_some_and(row_filter::eligible))
        {
            continue;
        }
        if projected
            || !query.group_by.is_empty()
            || query.having.is_some()
            || query.filter.is_some()
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported row function projection",
            ));
        }
        let alias = "\0row_function".to_string();
        let plan = table_function::plan(
            TableFunction::Routine(name.clone()),
            args.clone(),
            alias.clone(),
            vec![],
            columns,
            context,
            catalog,
        )?;
        let (slot, column) = plan
            .columns
            .iter()
            .enumerate()
            .find(|(_, c)| &c.name == field)
            .ok_or_else(|| SqlError::new("42703", format!("unknown composite field {field}")))?;
        expr.kind = ExprKind::Attribute(alias, slot, column.ty);
        columns.extend(plan.columns.clone());
        plans.push(plan);
        projected = true;
    }
    Ok(())
}

fn normalize(
    expr: &mut Expr,
    columns: &[Column],
    aliases: &BTreeMap<String, String>,
    catalog: &Catalog,
    depth: usize,
) -> Result<()> {
    if depth > 64 {
        return Err(limit("row function nesting limit exceeded"));
    }
    match &mut expr.kind {
        ExprKind::Field(inner, _) => normalize(inner, columns, aliases, catalog, depth + 1)?,
        ExprKind::Call(_, args) if args.len() == 1 => {
            normalize(&mut args[0], columns, aliases, catalog, depth + 1)?
        }
        ExprKind::Column(Some(alias), field) => {
            let relation = aliases
                .iter()
                .find_map(|(k, v)| (v == alias).then_some(k))
                .unwrap_or(alias);
            let Some((_, id)) = catalog.enum_types().base.row_types.get(relation) else {
                return Ok(());
            };
            let Some(oid) =
                catalog
                    .routines
                    .resolve_signature("public", field, &[Type::Composite(*id)])
            else {
                return Ok(());
            };
            if !catalog.routines.definitions[&oid]
                .sql
                .as_ref()
                .is_some_and(row_filter::eligible)
                || columns
                    .iter()
                    .any(|c| c.qualifier.as_ref() == Some(alias) && c.name == *field)
            {
                return Ok(());
            }
            expr.kind = ExprKind::Call(
                field.clone(),
                vec![Expr {
                    kind: ExprKind::WholeRow(alias.clone()),
                    position: expr.position,
                }],
            );
        }
        _ => (),
    }
    Ok(())
}
