//! ALTER TABLE records a future CLUSTER preference without rewriting rows.
use super::*;

impl Table {
    pub(super) fn clustered(&self) -> Option<&str> {
        self.options.as_ref()?.clustered.as_deref()
    }
}

pub(super) fn alter(c: &mut Catalog, name: RelationName, index: Option<String>) -> Result<Output> {
    name.require_public_write()?;
    let table = c
        .tables
        .get_mut(&name.name)
        .ok_or_else(|| SqlError::new("42P01", format!("relation \"{name}\" does not exist")))?;
    if let Some(index) = &index {
        if !table.index_names().any(|n| n == index) {
            return Err(SqlError::new(
                "42704",
                format!("index \"{index}\" for table \"{name}\" does not exist"),
            ));
        }
        let partial = if table
            .primary_key
            .as_ref()
            .is_some_and(|key| key.name == *index)
        {
            false
        } else if let Some(key) = table.unique_indexes.iter().find(|k| k.name == *index) {
            if key.invalid {
                return Err(SqlError::new("0A000", "cannot cluster on invalid index"));
            }
            key.predicate.is_some()
        } else if let Some(key) = table
            .ordered_indexes
            .iter()
            .find(|k| k.name.as_ref() == index)
        {
            key.predicate.is_some()
        } else {
            return Err(SqlError::new(
                "0A000",
                "clustering with this index is not supported",
            ));
        };
        if partial {
            return Err(SqlError::new("0A000", "cannot cluster on partial index"));
        }
    }
    if index.is_some() || table.clustered().is_some() {
        table.options.get_or_insert_with(Default::default).clustered = index.map(Into::into);
        c.column_catalogs = Default::default();
    }
    Ok(Output::command("ALTER TABLE"))
}
