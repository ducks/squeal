use super::*;

pub(super) fn execute(
    catalog: &mut Catalog,
    names: &[RelationName],
    context: EvaluationContext<'_>,
    options: &crate::sql::parser::TruncateOptions,
    notices: &mut Vec<SqlError>,
) -> Result<()> {
    let mut targets = BTreeSet::new();
    for (name, only) in names.iter().zip(&options.only) {
        catalog.require_ordinary(&name.name)?;
        require_writable_with_path(name, context.search_path, "relation")?;
        if catalog.views.contains_key(&name.name) || catalog.sequences.contains_key(&name.name) {
            return Err(SqlError::new(
                "42809",
                format!("\"{}\" is not a table", name.name),
            ));
        }
        if !catalog.tables.contains_key(&name.name) {
            return Err(SqlError::new(
                "42P01",
                format!("relation \"{name}\" does not exist"),
            ));
        }
        targets.insert(name.name.clone());
        if *only {
            if catalog.partitioned(&name.name) || catalog.partitions.roots.contains_key(&name.name)
            {
                return Err(SqlError::new("42809","cannot truncate only a partitioned table").hint("Do not specify the ONLY keyword, or use TRUNCATE ONLY on the partitions directly."));
            }
        } else {
            targets.extend(
                catalog
                    .descendants(&name.name)
                    .into_iter()
                    .map(str::to_owned),
            );
            expand_partitions(catalog, &name.name, &mut targets);
        }
    }
    let priority = |parent: &str| {
        names
            .iter()
            .position(|name| name.name == parent)
            .unwrap_or(names.len())
    };
    // Each round discovers direct dependents before following their own keys.
    loop {
        let mut referenced = BTreeMap::new();
        for target in &targets {
            let mut parent = target;
            loop {
                if let Some(oid) = catalog.relation_oids.get(parent) {
                    referenced.insert(*oid, parent);
                }
                let Some((next, ..)) = catalog.partitions.children.get(parent) else {
                    break;
                };
                parent = next;
            }
        }
        let mut additions = BTreeSet::new();
        let mut blockers = Vec::new();
        for (child, table) in &catalog.tables {
            if targets.contains(child) {
                continue;
            }
            if let Some(parent) = table
                .foreign_keys
                .iter()
                .filter_map(|key| referenced.get(&key.parent))
                .min_by_key(|n| priority(n))
            {
                blockers.push((child, parent));
                additions.insert(child.clone());
                expand_partitions(catalog, child, &mut additions);
            }
        }
        if additions.is_empty() {
            break;
        }
        if !options.cascade {
            let (child, parent) = blockers
                .into_iter()
                .min_by_key(|(n, p)| (priority(p), catalog.relation_oids.get(*n)))
                .expect("dependent table");
            return Err(SqlError::new(
                "0A000",
                "cannot truncate a table referenced in a foreign key constraint",
            )
            .detail(format!("Table \"{child}\" references \"{parent}\"."))
            .hint(format!(
                "Truncate table \"{child}\" at the same time, or use TRUNCATE ... CASCADE."
            )));
        }
        let mut additions: Vec<_> = additions.into_iter().collect();
        additions.sort_by_key(|n| catalog.relation_oids.get(n));
        for child in additions {
            if targets.insert(child.clone()) {
                notices.push(SqlError::new(
                    "00000",
                    format!("truncate cascades to table \"{child}\""),
                ));
            }
        }
    }
    let mut candidate = catalog.clone();
    candidate.class_catalog.take();
    candidate.column_catalogs = Default::default();
    for name in &targets {
        triggers::truncate(&mut candidate, name, false, context)?;
    }
    for name in &targets {
        let table = candidate.tables.get_mut(name).expect("validated table");
        table.rows = Default::default();
        table.heap = None;
        table.estimated_rows = None;
        candidate
            .relation_estimates
            .remove(&candidate.relation_oids[name]);
        for key in table.index_names() {
            candidate.relation_estimates.insert(
                candidate.relation_oids[key],
                relation_estimates::Estimates {
                    pages: 0,
                    tuples: -1.0,
                    visible: 0,
                    frozen: 0,
                },
            );
        }
        table.rebuild_indexes()?;
    }
    if options.restart {
        for (&id, owner) in &candidate.sequence_owners {
            if targets.contains(&owner.table) {
                let (_, definition, _) = candidate
                    .sequence(id)
                    .ok_or_else(|| limit("owned sequence missing"))?;
                candidate
                    .sequence_values
                    .insert(id, definition.initial_state());
                *candidate.restarted_sequences.entry(id).or_default() += 1;
            }
        }
    }
    for name in &targets {
        triggers::truncate(&mut candidate, name, true, context)?;
    }
    candidate.validate()?;
    *catalog = candidate;
    Ok(())
}

fn expand_partitions(catalog: &Catalog, root: &str, targets: &mut BTreeSet<String>) {
    let mut stack = vec![root.to_owned()];
    while let Some(parent) = stack.pop() {
        for (child, (p, ..)) in &catalog.partitions.children {
            if p == &parent && targets.insert(child.clone()) {
                stack.push(child.clone());
            }
        }
    }
}
