use super::*;

impl Catalog {
    pub(in crate::sql) fn stats_target(
        &self,
        schema: &str,
        name: &str,
        actor: Option<u32>,
    ) -> Result<(u32, Option<u32>)> {
        let missing = || {
            SqlError::new(
                "42P01",
                format!("relation \"{schema}.{name}\" does not exist"),
            )
        };
        // The internal separator must never let a public name address a scoped key.
        if scoped::unpack(name).is_some() {
            return Err(missing());
        }
        let key = if self.temporary.is_some() && schema == "pg_temp" {
            name.to_owned()
        } else {
            self.schema_relation(schema, name)?
        };
        let invalid = |kind: &str| {
            SqlError::new(
                "42809",
                format!("cannot modify statistics for relation \"{name}\""),
            )
            .detail(format!("This operation is not supported for {kind}."))
        };
        if self.sequences.contains_key(&key) {
            return Err(invalid("sequences"));
        }
        if self.views.contains_key(&key) {
            return Err(invalid("views"));
        }
        let oid = *self.relation_oids.get(&key).ok_or_else(missing)?;
        let (table, index) = if self.tables.contains_key(&key) {
            (oid, None)
        } else {
            let owner = self
                .tables
                .iter()
                .find_map(|(n, t)| t.index_names().any(|i| i == key).then_some(n))
                .ok_or_else(|| SqlError::new("0A000", "unsupported statistics target"))?;
            (self.relation_oids[owner], Some(oid))
        };
        if actor.is_some_and(|id| id != 10 && id != self.relation_owner(table)) {
            return Err(SqlError::new(
                "42501",
                format!("permission denied for table {name}"),
            ));
        }
        Ok((table, index))
    }
}
