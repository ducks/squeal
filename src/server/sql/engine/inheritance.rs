use super::*;
use crate::sql::parser::ColumnDefinition;

const MAX_PARENTS: usize = 8;

pub(super) fn bytes(parents: &[String]) -> usize {
    parents.iter().map(|p| p.len() + size_of::<String>()).sum()
}

fn conflicting(name: &str) -> SqlError {
    SqlError::new("42804", format!("column \"{name}\" has a type conflict"))
}

pub(super) fn columns(
    catalog: &Catalog,
    local: Vec<ColumnDefinition>,
    parents: Vec<RelationName>,
    path: crate::sql::SearchPath,
    notices: &mut Vec<crate::sql::Notice>,
) -> Result<(Vec<ColumnDefinition>, Vec<String>)> {
    if parents.is_empty() {
        return Ok((local, Vec::new()));
    }
    if parents.len() > MAX_PARENTS {
        return Err(limit("too many inheritance parents"));
    }
    let mut names = Vec::new();
    let mut result: Vec<ColumnDefinition> = Vec::new();
    for parent in parents {
        require_writable_with_path(&parent, path, "relation")?;
        if names.contains(&parent.name) {
            return Err(SqlError::new(
                "42P07",
                format!("relation \"{parent}\" would be inherited from more than once"),
            ));
        }
        if catalog.views.contains_key(&parent.name) || catalog.sequences.contains_key(&parent.name)
        {
            return Err(SqlError::new(
                "42809",
                format!("\"{parent}\" is not a table"),
            ));
        }
        let table = table_with_path(catalog, &parent, path)?;
        if !table.defaults.is_empty() || !table.checks.is_empty() {
            return Err(SqlError::new(
                "0A000",
                "inheriting defaults and CHECK constraints is not supported",
            ));
        }
        names.push(parent.name);
        for (i, column) in table.columns.iter().enumerate() {
            let required = table.inherited_requirement(i).then(|| {
                table
                    .not_null_names
                    .as_ref()
                    .and_then(|m| m.get(&i))
                    .cloned()
            });
            if let Some(existing) = result.iter_mut().find(|def| def.0 == column.name) {
                notices.push(crate::sql::SqlError::new(
                    "00000",
                    format!(
                        "merging multiple inherited definitions of column \"{}\"",
                        column.name
                    ),
                ));
                if existing.1 != column.ty {
                    return Err(conflicting(&column.name));
                }
                existing.2 = existing.2.take().or(required);
            } else {
                result.push((column.name.clone(), column.ty, required, None));
            }
        }
    }
    let mut seen = BTreeSet::new();
    for (position, (name, ty, required, default)) in local.into_iter().enumerate() {
        if !seen.insert(name.clone()) {
            return Err(SqlError::new(
                "42701",
                format!("column \"{name}\" specified more than once"),
            ));
        }
        if let Some(index) = result.iter().position(|def| def.0 == name) {
            let prefix = if position == index { "" } else { "moving and " };
            notices.push(crate::sql::SqlError::new(
                "00000",
                format!("{prefix}merging column \"{name}\" with inherited definition"),
            ));
            let existing = &mut result[index];
            if existing.1 != ty {
                return Err(conflicting(&name));
            }
            existing.2 = required.or(existing.2.take());
            existing.3 = default;
        } else {
            result.push((name, ty, required, default));
        }
    }
    Ok((result, names))
}

pub(super) fn validate(catalog: &Catalog) -> Result<()> {
    let invalid = || limit("invalid stored inheritance metadata");
    for (name, child) in &catalog.tables {
        if child.parents.is_empty() {
            continue;
        }
        // INHERITS is only supported at creation. Strictly older parent OIDs
        // rule out cycles without a recursive traversal during recovery.
        let oid = catalog.relation_oids.get(name).ok_or_else(invalid)?;
        if child.parents.len() > MAX_PARENTS {
            return Err(invalid());
        }
        let mut seen = BTreeSet::new();
        let mut columns = BTreeMap::new();
        for parent in &child.parents {
            if !seen.insert(parent) || catalog.relation_oids.get(parent).ok_or_else(invalid)? >= oid
            {
                return Err(invalid());
            }
            let table = catalog.tables.get(parent).ok_or_else(invalid)?;
            if !table.defaults.is_empty() || !table.checks.is_empty() {
                return Err(invalid());
            }
            for (i, column) in table.columns.iter().enumerate() {
                let next = columns.len();
                let index = *columns.entry(&column.name).or_insert(next);
                let target = child.columns.get(index).ok_or_else(invalid)?;
                if column.name != target.name
                    || column.ty != target.ty
                    || table.inherited_requirement(i) && !child.not_null.contains(&index)
                {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(())
}

impl Catalog {
    pub(super) fn has_children(&self, name: &str) -> bool {
        self.tables
            .values()
            .any(|table| table.parents.iter().any(|p| p == name))
    }

    pub(super) fn descendants(&self, name: &str) -> Vec<&str> {
        let mut queue = Vec::new();
        let mut seen = BTreeSet::new();
        let mut current = name;
        let mut cursor = 0;
        loop {
            let start = queue.len();
            for (child, table) in &self.tables {
                if table.parents.iter().any(|p| p == current) && seen.insert(child) {
                    queue.push(child.as_str());
                }
            }
            queue[start..].sort_by_key(|n| self.relation_oids.get(*n));
            let Some(&next) = queue.get(cursor) else {
                break;
            };
            current = next;
            cursor += 1;
        }
        queue
    }
}

pub(super) struct Part<'a> {
    pub(super) table: &'a Table,
    pub(super) name: String,
    pub(super) restriction: Option<(usize, bool)>,
    generation: generated::Plan,
    pub(super) indexes: Vec<usize>,
}

pub(super) fn source<'a>(
    catalog: &'a Catalog,
    name: &str,
    root: &'a Table,
    only: bool,
) -> Result<SourceKind<'a>> {
    let children = if only {
        Vec::new()
    } else {
        catalog.descendants(name)
    };
    let generation = generated::Plan::compile(&root.columns, &root.defaults)?;
    if children.is_empty() && !generation.has_virtual() {
        return Ok(SourceKind::Table(root, name.into()));
    }
    let mut parts = vec![Part {
        table: root,
        name: name.into(),
        restriction: None,
        generation,
        indexes: (0..root.columns.len()).collect(),
    }];
    for child in children {
        let table = &catalog.tables[child];
        let indexes = root
            .columns
            .iter()
            .map(|col| {
                table
                    .columns
                    .iter()
                    .position(|c| c.name == col.name && c.ty == col.ty)
                    .ok_or_else(|| limit("invalid inherited column"))
            })
            .collect::<Result<Vec<_>>>()?;
        parts.push(Part {
            table,
            name: child.into(),
            restriction: None,
            generation: generated::Plan::default(),
            indexes,
        });
    }
    Ok(SourceKind::Inherited(parts))
}

pub(super) fn rows(parts: &[Part<'_>]) -> Result<Vec<Vec<Value>>> {
    let mut rows = Vec::new();
    let mut bytes = 0usize;
    for part in parts {
        for row in part.table.rows.iter() {
            if rows.len() == MAX_ROWS {
                return Err(limit("inheritance scan row limit exceeded"));
            }
            let mut projected = Vec::with_capacity(part.indexes.len());
            for &index in &part.indexes {
                let value = &row[index];
                bytes = bytes
                    .checked_add(value.bytes())
                    .filter(|n| *n <= MAX_BYTES)
                    .ok_or_else(|| limit("inheritance scan memory limit exceeded"))?;
                projected.push(value.clone());
            }
            part.generation.project(&mut projected, true)?;
            if part
                .restriction
                .is_none_or(|(i, negate)| (projected[i] == Value::Null) != negate)
            {
                rows.push(projected);
            }
        }
    }
    Ok(rows)
}

#[test]
fn recovery_rejects_invalid_parentage() {
    let mut catalog = Catalog::default();
    for sql in [
        "CREATE TABLE parent (x int, y text)",
        "CREATE TABLE child (z int) INHERITS (parent)",
    ] {
        crate::sql::run(sql, &mut catalog).unwrap();
    }
    catalog.validate().unwrap();
    for parents in [vec!["missing"], vec!["parent", "parent"], vec!["child"]] {
        let mut bad = catalog.clone();
        bad.tables.get_mut("child").unwrap().parents =
            parents.into_iter().map(String::from).collect();
        assert!(bad.validate().is_err());
    }
    catalog.tables.get_mut("child").unwrap().columns.swap(0, 1);
    assert!(catalog.validate().is_err());
}
