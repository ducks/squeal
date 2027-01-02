use super::*;

pub(super) fn temporary_cascade(
    catalog: &mut Catalog,
    names: &[RelationName],
    path: super::super::SearchPath,
    notices: &mut Vec<SqlError>,
) -> Result<()> {
    let mut staged = catalog.clone();
    let mut dependencies = BTreeMap::<u32, Vec<String>>::new();
    for (name, def) in &catalog.views {
        for oid in view_query::StoredQuery::decode(def.as_bytes())?.dependency_oids() {
            dependencies.entry(oid).or_default().push(name.clone());
        }
    }
    let mut pending = names
        .iter()
        .filter_map(|n| catalog.relation_oids.get(&n.name).copied())
        .collect::<Vec<_>>();
    let mut views = BTreeMap::new();
    while let Some(id) = pending.pop() {
        if let Some(dependents) = dependencies.remove(&id) {
            for view in dependents {
                let oid = catalog.relation_oids[&view];
                if views.insert(oid, view).is_none() {
                    pending.push(oid);
                }
            }
        }
    }
    for (&id, view) in &views {
        staged.views.remove(view);
        staged.relation_oids.remove(view);
        staged.namespaces.acls.remove(id);
        staged.relation_comments.remove(&id);
    }
    staged.class_catalog.take();
    staged.description_catalog.take();
    staged.column_catalogs = Default::default();
    execute(&mut staged, names, path)?;
    staged.validate()?;
    let details = views
        .values()
        .map(|n| format!("drop cascades to view {}", crate::sql::regclass::quote(n)))
        .collect::<Vec<_>>();
    match details.as_slice() {
        [] => (),
        [line] => notices.push(SqlError::new("00000", line.clone())),
        _ => notices.push(
            SqlError::new(
                "00000",
                format!("drop cascades to {} other objects", details.len()),
            )
            .detail(details.join("\n")),
        ),
    }
    *catalog = staged;
    Ok(())
}

pub(super) fn execute(
    catalog: &mut Catalog,
    names: &[RelationName],
    path: super::super::SearchPath,
) -> Result<()> {
    let mut targets = BTreeSet::new();
    let mut indexes = Vec::new();
    for name in names {
        require_writable_with_path(name, path, "table")?;
        if !targets.insert(name.name.as_str()) {
            continue;
        }
        catalog.require_no_view_dependents(&name.name)?;
        if catalog.is_foreign_table(&name.name) {
            return Err(
                SqlError::new("42809", format!("\"{}\" is not a table", name.name))
                    .hint("Use DROP FOREIGN TABLE to remove a foreign table."),
            );
        }
        if catalog.views.contains_key(&name.name) {
            return Err(
                SqlError::new("42809", format!("\"{}\" is not a table", name.name))
                    .hint("Use DROP VIEW to remove a view."),
            );
        }
        if catalog.sequences.contains_key(&name.name) {
            return Err(
                SqlError::new("42809", format!("\"{}\" is not a table", name.name))
                    .hint("Use DROP SEQUENCE to remove a sequence."),
            );
        }

        let owner = table(catalog, name).map_err(|e| {
            if e.code == "42P01" {
                SqlError::new("42P01", format!("table \"{name}\" does not exist"))
            } else {
                e
            }
        })?;
        indexes.extend(owner.index_names().map(str::to_owned));
    }
    let mut children = BTreeSet::new();
    for root in &targets {
        catalog.expand_partitions(root, &mut children);
    }
    for child in &children {
        if targets.insert(child.as_str()) {
            catalog.require_no_view_dependents(child)?;
            indexes.extend(catalog.tables[child].index_names().map(str::to_owned));
        }
    }
    for index in &indexes {
        catalog.require_no_view_dependents(index)?;
    }
    // Only dependencies from relations that survive this statement can block it.
    for (child, table) in &catalog.tables {
        if targets.contains(child.as_str()) {
            continue;
        }
        if let Some(action) = table
            .rules
            .iter()
            .filter_map(rules::Rule::insert)
            .find(|a| targets.contains(a.target.name.as_str()))
        {
            return Err(SqlError::new(
                "2BP01",
                format!(
                    "cannot drop table {} because other objects depend on it",
                    action.target.name
                ),
            ));
        }
        if let Some(name) = table.parents.iter().find(|p| targets.contains(p.as_str())) {
            return Err(SqlError::new(
                "2BP01",
                format!("cannot drop table {name} because other objects depend on it"),
            ));
        }
    }
    for name in &targets {
        if let Some((_, id)) = catalog.enum_types().base.row_types.get(*name) {
            for (key, table) in &catalog.tables {
                if !targets.contains(key.as_str()) {
                    for (constraint, sql) in &table.checks {
                        if checks::row_casts(sql, catalog.enum_types())?.contains(id) {
                            return Err(SqlError::new(
                                "2BP01",
                                format!(
                                    "cannot drop table {name} because other objects depend on it"
                                ),
                            )
                            .detail(format!(
                                "constraint {constraint} on table {key} depends on type {name}"
                            ))
                            .hint("Use DROP ... CASCADE to drop the dependent objects too."));
                        }
                    }
                }
                if !targets.contains(key.as_str())
                    && let Some((&index, _)) = table.defaults.iter().find(|(_, d)| d.uses_row(*id))
                {
                    return Err(SqlError::new(
                        "2BP01",
                        format!("cannot drop table {name} because other objects depend on it"),
                    )
                    .detail(format!(
                        "default value for column {} of table {key} depends on type {name}",
                        table.columns[index].name
                    ))
                    .hint("Use DROP ... CASCADE to drop the dependent objects too."));
                }
                if !targets.contains(key.as_str())
                    && let Some(column) =
                        table.columns.iter().find(|c| c.ty == Type::Composite(*id))
                {
                    return Err(SqlError::new(
                        "2BP01",
                        format!("cannot drop table {name} because other objects depend on it"),
                    )
                    .detail(format!(
                        "column {} of table {key} depends on type {name}",
                        column.name
                    ))
                    .hint("Use DROP ... CASCADE to drop the dependent objects too."));
                }
            }
        }
        if let Some((_, id)) = catalog.enum_types().base.row_types.get(*name)
            && catalog
                .routines
                .definitions
                .values()
                .filter_map(|d| d.sql.as_ref())
                .any(|s| {
                    s.declared_args()
                        .iter()
                        .any(|(_, ty, _)| *ty == Type::Composite(*id))
                })
        {
            return Err(SqlError::new(
                "2BP01",
                format!("cannot drop table {name} because other objects depend on it"),
            ));
        }
        foreign_key::require_unreferenced(catalog, name, &targets)?;
    }
    catalog.remove_owned_sequences(&targets)?;
    for index in indexes {
        catalog.partitions.indexes.remove(&index);
        if let Some(oid) = catalog.relation_oids.remove(&index) {
            catalog.relation_comments.remove(&oid);
            catalog.relation_estimates.remove(&oid);
            catalog.index_nodes.remove(&oid);
        }
    }
    for name in targets {
        catalog.partitions.children.remove(name);
        catalog.partitions.roots.remove(name);
        catalog.partitions.lists.remove(name);
        catalog.partitions.divisors.remove(name);
        catalog.partitions.range_offsets.remove(name);
        catalog.partitions.orders.remove(name);
        catalog.partitions.row_keys.remove(name);
        catalog.partitions.tuple_bounds.remove(name);
        catalog.partitions.text_keys.remove(name);
        catalog.partitions.text_bounds.remove(name);
        catalog.partitions.defaults.remove(name);
        catalog.range_keys.remove(name);
        if let Some(e) = &mut catalog.enums {
            e.base.tables.remove(name);
            if let Some((_, id)) = e.base.row_types.remove(name) {
                e.base.composites.remove(&id);
                catalog.enum_type_catalog.take();
            }
        }
        catalog.tables.remove(name);
        if let Some(oid) = catalog.relation_oids.remove(name) {
            catalog.statistics.retain(|_, s| s.table != oid);
            catalog.namespaces.acls.remove(oid);
            catalog.relation_comments.remove(&oid);
            catalog.relation_estimates.remove(&oid);
            catalog.index_nodes.remove(&oid);
        }
    }
    catalog.description_catalog.take();
    Ok(())
}

pub(super) fn expand_inheritance(
    catalog: &Catalog,
    names: &mut Vec<RelationName>,
    notices: &mut Vec<SqlError>,
) {
    let mut seen: BTreeSet<_> = names.iter().map(|n| n.name.clone()).collect();
    let mut stack: Vec<_> = names.iter().rev().map(|n| n.name.clone()).collect();
    let mut extra = Vec::new();
    while let Some(parent) = stack.pop() {
        if seen.insert(parent.clone()) {
            extra.push(parent.clone());
        } else if !names.iter().any(|n| n.name == parent) {
            continue;
        }
        let mut children: Vec<_> = catalog
            .tables
            .iter()
            .filter(|(n, t)| {
                t.parents.contains(&parent)
                    && !seen.contains(*n)
                    && !catalog.partitions.children.contains_key(*n)
            })
            .map(|(n, _)| n.clone())
            .collect();
        children.sort_by_key(|n| std::cmp::Reverse(catalog.relation_oids.get(n)));
        stack.extend(children);
    }
    let details: Vec<_> = extra
        .iter()
        .map(|n| format!("drop cascades to table {n}"))
        .collect();
    match details.as_slice() {
        [] => return,
        [line] => notices.push(SqlError::new("00000", line.clone())),
        _ => notices.push(
            SqlError::new(
                "00000",
                format!("drop cascades to {} other objects", details.len()),
            )
            .detail(details.join("\n")),
        ),
    }
    names.extend(extra.into_iter().map(|n| RelationName::new(None, n)));
}
