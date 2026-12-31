use super::super::parser::DeleteAction;
use super::*;

pub(super) fn check_references(
    catalog: &Catalog,
    table_name: &str,
    after: &[Vec<Value>],
    deleting: bool,
) -> Result<()> {
    let parent = &catalog.tables[table_name];
    let oid = catalog
        .relation_oids
        .get(table_name)
        .ok_or_else(|| limit("missing parent identity"))?;
    for (child, table) in &catalog.tables {
        for fk in table.foreign_keys.iter().filter(|fk| fk.parent == *oid) {
            // A single statement can remove both sides of a self-reference.
            let children: Box<dyn Iterator<Item = &Vec<Value>> + '_> = if child == table_name {
                Box::new(after.iter())
            } else {
                Box::new(catalog.partition_rows(child))
            };
            let mut needed = BTreeSet::new();
            for row in children {
                if let Some(value) = foreign_key::key(&row[fk.column])? {
                    needed.insert(value);
                }
            }
            if needed.is_empty() {
                continue;
            }
            for row in after {
                if let Some(value) = foreign_key::key(&row[fk.parent_column])? {
                    needed.remove(&value);
                }
            }
            // Newly assigned orphan keys are diagnosed by the outgoing check.
            if needed.is_empty() {
                continue;
            }
            for row in &parent.rows {
                let Some(value) = foreign_key::key(&row[fk.parent_column])? else {
                    continue;
                };
                if !needed.contains(&value) {
                    continue;
                }
                if deleting && fk.on_delete != DeleteAction::NoAction {
                    return Err(SqlError::new(
                        "0A000",
                        format!(
                            "referential action for constraint \"{}\" is not supported",
                            fk.name
                        ),
                    ));
                }
                let field = &parent.columns[fk.parent_column].name;
                let mut error = SqlError::new(
                    "23503",
                    format!("update or delete on table \"{table_name}\" violates foreign key constraint \"{}\" on table \"{child}\"", fk.name),
                )
                .detail(format!("Key ({field})=({value}) is still referenced from table \"{child}\"."));
                error.constraint = Some(fk.name.clone().into());
                return Err(error);
            }
        }
    }
    Ok(())
}
