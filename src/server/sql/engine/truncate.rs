use super::*;

pub(super) fn execute(
    catalog: &mut Catalog,
    names: &[RelationName],
    path: super::super::SearchPath,
    restart: bool,
) -> Result<()> {
    let mut targets = BTreeSet::new();
    for name in names {
        catalog.require_ordinary(&name.name)?;
        require_writable_with_path(name, path, "relation")?;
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
        targets.extend(
            catalog
                .descendants(&name.name)
                .into_iter()
                .map(str::to_owned),
        );
    }
    for (child, table) in &catalog.tables {
        if targets.contains(child) {
            continue;
        }
        for key in &table.foreign_keys {
            if let Some(parent) = targets
                .iter()
                .find(|p| catalog.relation_oids.get(*p) == Some(&key.parent))
            {
                return Err(SqlError::new(
                    "0A000",
                    "cannot truncate a table referenced in a foreign key constraint",
                )
                .detail(format!("Table \"{child}\" references \"{parent}\"."))
                .hint(format!(
                    "Truncate table \"{child}\" at the same time, or use TRUNCATE ... CASCADE."
                )));
            }
        }
    }
    let mut candidate = catalog.clone();
    candidate.class_catalog.take();
    candidate.column_catalogs = Default::default();
    for name in &targets {
        let table = candidate.tables.get_mut(name).expect("validated table");
        table.rows = Default::default();
        table.heap = None;
        table.estimated_rows = None;
        table.rebuild_indexes()?;
    }
    if restart {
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
    candidate.validate()?;
    *catalog = candidate;
    Ok(())
}
