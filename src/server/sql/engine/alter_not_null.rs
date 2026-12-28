use super::*;

impl Table {
    pub(super) fn inherited_requirement(&self, index: usize) -> bool {
        self.not_null.contains(&index)
            && !self
                .not_null_names
                .as_ref()
                .and_then(|names| names.get(&index))
                .and_then(|name| self.constraint_oids.get(name))
                .is_some_and(|id| id.no_inherit)
    }
}

pub(super) fn execute(
    catalog: &mut Catalog,
    name: RelationName,
    column: String,
    set: bool,
    only: bool,
    path: super::super::SearchPath,
) -> Result<Output> {
    require_writable_with_path(&name, path, "relation")?;
    table_with_path(catalog, &name, path)?;
    let mut candidate = catalog.clone();
    let mut targets = vec![name.name.as_str()];
    if !only {
        targets.extend(catalog.descendants(&name.name));
    }
    let mut used = catalog.constraint_names();
    let mut inherited_name = None;
    for target in targets {
        let original = &catalog.tables[target];
        let i = original
            .columns
            .iter()
            .position(|c| c.name == column)
            .ok_or_else(|| {
                SqlError::new(
                    "42703",
                    format!("column \"{column}\" of relation \"{target}\" does not exist"),
                )
            })?;
        let local = target == name.name;
        if original.generation(i).is_some() || original.parents.len() > 1 {
            return Err(SqlError::new(
                "0A000",
                "altering this column constraint is unsupported",
            ));
        }
        let inherited = original.parents.iter().any(|parent| {
            let parent = &catalog.tables[parent];
            parent
                .columns
                .iter()
                .enumerate()
                .any(|(j, c)| c.name == column && parent.inherited_requirement(j))
        });
        let table = candidate.tables.get_mut(target).unwrap();
        let names = table
            .not_null_names
            .as_mut()
            .ok_or_else(|| limit("missing constraint names"))?;
        if set {
            if let Some(label) = names.get(&i) {
                let id = table
                    .constraint_oids
                    .get_mut(label)
                    .ok_or_else(|| limit("missing constraint identity"))?;
                if local {
                    id.local = true;
                    inherited_name = Some(label.clone());
                }
                if id.no_inherit && !only {
                    return Err(SqlError::new(
                        "0A000",
                        "cannot merge a non-inheritable constraint",
                    ));
                }
                continue;
            }
            if table.rows.iter().any(|r| r[i] == Value::Null) {
                return Err(SqlError::new(
                    "23502",
                    format!("column \"{column}\" of relation \"{target}\" contains null values"),
                ));
            }
            let label = not_null::choose(
                target,
                &column,
                inherited_name.clone(),
                &mut BTreeSet::new(),
                &mut used,
                names,
            )?;
            inherited_name = Some(label.clone());
            table.not_null.insert(i);
            names.insert(i, label.clone());
            candidate.refresh_constraints(target)?;
            let id = candidate
                .tables
                .get_mut(target)
                .unwrap()
                .constraint_oids
                .get_mut(&label)
                .unwrap();
            id.local = local;
            id.no_inherit = only;
        } else {
            let Some(label) = names.get(&i) else { continue };
            if local && inherited {
                return Err(SqlError::new("42P16", "cannot drop inherited constraint"));
            }
            if !local && (!inherited || table.constraint_oids.get(label).is_some_and(|id| id.local))
            {
                continue;
            }
            if table
                .primary_key
                .as_ref()
                .is_some_and(|key| key.columns.contains(&i))
            {
                return Err(SqlError::new(
                    "42P16",
                    format!("column \"{column}\" is in a primary key"),
                ));
            }
            if let Some(index) = original.replica_index() {
                if original.replica_columns(index)?.contains(&i) {
                    return Err(SqlError::new(
                        "42P16",
                        format!("column \"{column}\" is in index used as replica identity"),
                    ));
                }
            }
            table.not_null.remove(&i);
            names.remove(&i);
            candidate.refresh_constraints(target)?;
        }
    }
    candidate.validate()?;
    *catalog = candidate;
    Ok(Output::command("ALTER TABLE"))
}
