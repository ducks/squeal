use super::*;

// Only ordinary heaps with no dependent expressions may be physically
// rewritten. Attribute offsets in every surviving index descriptor move with
// the compacted row.
pub(super) fn execute(
    catalog: &mut Catalog,
    name: RelationName,
    column: String,
    target: Option<Type>,
    path: crate::sql::SearchPath,
) -> Result<Output> {
    require_writable_with_path(&name, path, "relation")?;
    let table = table_with_path(catalog, &name, path)?;
    let key = &name.name;
    catalog.require_no_view_dependents(key)?;
    let i = table
        .columns
        .iter()
        .position(|c| c.name == column)
        .ok_or_else(|| {
            SqlError::new(
                "42703",
                format!("column \"{column}\" of relation \"{key}\" does not exist"),
            )
        })?;
    let oid = catalog.relation_oids[key];
    if table.constraint_oids.len()
        != table
            .unique_indexes
            .iter()
            .filter(|i| i.constraint.is_some())
            .count()
            + if target.is_some() {
                table.not_null.len()
            } else {
                0
            }
        || table
            .unique_indexes
            .iter()
            .any(|idx| !idx.matches_key(&idx.columns))
        || !table.defaults.is_empty()
        || !table.parents.is_empty()
        || !table.triggers.is_empty()
        || table.index_names().count() != table.gist_indexes.len() + table.unique_indexes.len()
        || catalog.partitioned(key)
        || catalog.has_children(key)
        || catalog.materialized(key)
        || catalog.relation_comments.contains_key(&oid)
        || catalog
            .sequence_owners
            .values()
            .any(|owner| owner.table == *key)
        || catalog
            .tables
            .values()
            .any(|t| t.foreign_keys.iter().any(|fk| fk.parent == oid))
    {
        return Err(SqlError::new(
            "0A000",
            "cannot rewrite columns with these dependencies",
        ));
    }
    let mut staged = catalog.clone();
    let t = staged.tables.get_mut(key).unwrap();
    if let Some(ty) = target {
        if !matches!(
            (t.columns[i].ty, ty),
            (Type::Int2, Type::Int4 | Type::Int8) | (Type::Int4, Type::Int8)
        ) {
            return Err(SqlError::new(
                "0A000",
                "only widening integer conversions are supported",
            ));
        }
        t.columns[i].ty = ty;
    } else {
        if t.columns.len() == 1 {
            return Err(SqlError::new("0A000", "zero-column tables are unsupported"));
        }
        for idx in &t.gist_indexes {
            if idx.column == i || idx.include.contains(&i) {
                catalog.require_no_view_dependents(&idx.name)?;
                let oid = staged
                    .relation_oids
                    .remove(&idx.name)
                    .ok_or_else(|| limit("missing index identity"))?;
                staged.relation_comments.remove(&oid);
                staged.relation_estimates.remove(&oid);
            }
        }
        t.gist_indexes
            .retain(|idx| idx.column != i && !idx.include.contains(&i));
        for idx in &mut t.gist_indexes {
            for slot in std::iter::once(&mut idx.column).chain(&mut idx.include) {
                if *slot > i {
                    *slot -= 1;
                }
            }
        }
        let removed =
            |idx: &index::Definition| idx.columns.contains(&i) || idx.include.contains(&i);
        for idx in t.unique_indexes.iter().filter(|idx| removed(idx)) {
            catalog.require_no_view_dependents(&idx.name)?;
            let oid = staged
                .relation_oids
                .remove(&idx.name)
                .ok_or_else(|| limit("missing index identity"))?;
            staged.relation_comments.remove(&oid);
            staged.relation_estimates.remove(&oid);
        }
        t.unique_indexes.retain(|idx| !removed(idx));
        for idx in &mut t.unique_indexes {
            for slot in idx.columns.iter_mut().chain(&mut idx.include) {
                if *slot > i {
                    *slot -= 1;
                }
            }
        }
        t.columns.remove(i);
        t.rows = t
            .rows
            .iter()
            .cloned()
            .map(|mut row| {
                row.remove(i);
                row
            })
            .collect::<Vec<_>>()
            .into();
    }
    if let Some(opts) = &mut t.options {
        opts.external.retain(|&slot| slot != i);
        if target.is_none() {
            for slot in &mut opts.external {
                if *slot > i {
                    *slot -= 1;
                }
            }
        }
    }
    t.heap = None;
    t.null_counts = None;
    t.attribute_stats.retain(|s| s.column != i);
    if target.is_none() {
        for s in &mut t.attribute_stats {
            if s.column > i {
                s.column -= 1;
            }
        }
    }
    t.rebuild_indexes()?;
    staged.ensure_toast(key)?;
    staged.refresh_constraints(key)?;
    staged.description_catalog.take();
    staged.validate()?;
    *catalog = staged;
    Ok(Output::command("ALTER TABLE"))
}
