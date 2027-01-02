use super::*;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(in crate::sql) enum Identity {
    Default,
    MissingIndex,
    Full,
    Nothing,
    Index(String),
}

impl Table {
    pub(super) fn forget_index_marks(&mut self, name: &str) {
        if self.clustered() == Some(name) {
            self.options.as_mut().unwrap().clustered = None;
        }
        if self.replica_index() == Some(name) {
            self.replica = Some(Box::new(Identity::MissingIndex));
        }
    }
    pub(super) fn replica_mode(&self) -> u8 {
        match self.replica.as_deref() {
            Some(Identity::Full) => b'f',
            Some(Identity::Nothing) => b'n',
            Some(Identity::Index(_) | Identity::MissingIndex) => b'i',
            _ => b'd',
        }
    }
    pub(super) fn replica_index(&self) -> Option<&str> {
        match self.replica.as_deref() {
            Some(Identity::Index(name)) => Some(name),
            _ => None,
        }
    }
    pub(super) fn replica_columns(&self, index: &str) -> Result<&[usize]> {
        let invalid = |kind: &str| {
            SqlError::new(
                if kind == "non-unique" {
                    "42809"
                } else {
                    "0A000"
                },
                format!("cannot use {kind} index \"{index}\" as replica identity"),
            )
        };
        if self.deferrable(index) {
            return Err(invalid("non-immediate"));
        }
        if let Some(key) = self.primary_key.as_ref().filter(|k| k.name == index) {
            if key.deferred {
                return Err(invalid("non-immediate"));
            }
            return Ok(&key.columns);
        }
        let Some(key) = self.unique_indexes.iter().find(|i| i.name == index) else {
            return Err(invalid("non-unique"));
        };
        if key.invalid || key.constraint == Some(table_key::Kind::Exclusion) {
            return Err(invalid("non-unique"));
        }
        if key.attributes().contains(&0) {
            return Err(invalid("expression"));
        }
        if key.predicate.is_some() {
            return Err(invalid("partial"));
        }
        Ok(&key.columns)
    }
    pub(super) fn validate_replica(&self) -> Result<()> {
        if let Some(index) = self.replica_index() {
            for &column in self.replica_columns(index)? {
                if let Some(label) = self.unvalidated_not_null(column) {
                    let name = &self.columns[column].name;
                    return Err(SqlError::new(
                        "55000",
                        format!("cannot use index \"{index}\" as replica identity"),
                    )
                    .detail(format!(
                        "The constraint \"{label}\" on column \"{name}\" is marked NOT VALID."
                    ))
                    .hint(
                        "You might need to validate it using ALTER TABLE ... VALIDATE CONSTRAINT.",
                    ));
                }
                if !self.not_null.contains(&column) {
                    let name = &self.columns[column].name;
                    return Err(SqlError::new(
                        "42809",
                        format!(
                            "index \"{index}\" cannot be used as replica identity because column \"{name}\" is nullable"
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}
pub(super) fn alter(c: &mut Catalog, name: RelationName, identity: Identity) -> Result<Output> {
    name.require_public_write()?;
    let table = c
        .tables
        .get_mut(&name.name)
        .ok_or_else(|| SqlError::new("42P01", format!("relation \"{name}\" does not exist")))?;
    if let Identity::Index(index) = &identity {
        if !c.relation_oids.contains_key(index) {
            return Err(SqlError::new(
                "42704",
                format!("index \"{index}\" for table \"{name}\" does not exist"),
            ));
        }
        if !table.index_names().any(|n| n == index) {
            return Err(SqlError::new(
                "42809",
                format!("\"{index}\" is not an index for table \"{name}\""),
            ));
        }
    }
    let old = std::mem::replace(
        &mut table.replica,
        (identity != Identity::Default).then(|| Box::new(identity)),
    );
    if let Err(err) = table.validate_replica() {
        table.replica = old;
        return Err(err);
    }
    c.column_catalogs = Default::default();
    Ok(Output::command("ALTER TABLE"))
}
