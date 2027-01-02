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

impl Table {
    pub(super) fn unvalidated_not_null(&self, index: usize) -> Option<&str> {
        let label = self.not_null_names.as_ref()?.get(&index)?;
        self.constraint_oids
            .get(label)?
            .unvalidated
            .then_some(label.as_str())
    }
}
pub(super) fn validate(
    catalog: &mut Catalog,
    name: RelationName,
    label: String,
    column: Option<String>,
    path: crate::sql::SearchPath,
) -> Result<Output> {
    require_writable_with_path(&name, path, "table")?;
    let original = table_with_path(catalog, &name, path)?;
    let key = &name.name;
    if !original.parents.is_empty()
        || catalog.has_children(key)
        || catalog.partitioned(key)
        || catalog.materialized(key)
    {
        return Err(SqlError::new(
            "0A000",
            "constraint validation requires an ordinary table",
        ));
    }
    let mut staged = catalog.clone();
    let t = staged.tables.get_mut(key).unwrap();
    if column.is_none() && t.checks.contains_key(&label) {
        if t.constraint_oids[&label].unenforced {
            return Err(SqlError::new(
                "0A000",
                "cannot validate an unenforced constraint",
            ));
        }
        checks::validate(t, &label, key, catalog)?;
        t.constraint_oids.get_mut(&label).unwrap().unvalidated = false;
        staged.column_catalogs = Default::default();
        staged.validate()?;
        *catalog = staged;
        return Ok(Output::command("ALTER TABLE"));
    }
    let names = t
        .not_null_names
        .as_mut()
        .ok_or_else(|| limit("missing constraint names"))?;
    if let Some(col) = column {
        let i = t
            .columns
            .iter()
            .position(|c| c.name == col)
            .ok_or_else(|| {
                SqlError::new(
                    "42703",
                    format!("column \"{col}\" of relation \"{name}\" does not exist"),
                )
            })?;
        if t.constraint_oids.contains_key(&label) {
            return Err(SqlError::new(
                "42710",
                format!("constraint \"{label}\" for relation \"{name}\" already exists"),
            ));
        }
        if !t.not_null.insert(i) {
            return Err(SqlError::new(
                "0A000",
                "column already has a NOT NULL constraint",
            ));
        }
        names.insert(i, label.clone());
        staged.refresh_constraints(key)?;
        staged
            .tables
            .get_mut(key)
            .unwrap()
            .constraint_oids
            .get_mut(&label)
            .unwrap()
            .unvalidated = true;
    } else {
        let id = t.constraint_oids.get_mut(&label).ok_or_else(|| {
            SqlError::new(
                "42704",
                format!("constraint \"{label}\" of relation \"{name}\" does not exist"),
            )
        })?;
        let (&i, _) = names
            .iter()
            .find(|(_, n)| **n == label)
            .ok_or_else(|| SqlError::new("0A000", "only NOT NULL validation is supported"))?;
        if t.rows.iter().any(|r| r[i] == Value::Null) {
            return Err(SqlError::new(
                "23502",
                format!(
                    "column \"{}\" of relation \"{name}\" contains null values",
                    t.columns[i].name
                ),
            ));
        }
        id.unvalidated = false;
    }
    staged.column_catalogs = Default::default();
    staged.validate()?;
    *catalog = staged;
    Ok(Output::command("ALTER TABLE"))
}
