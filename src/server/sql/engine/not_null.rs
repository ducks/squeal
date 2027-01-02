// Defaults and row payloads are charged separately by callers.
pub(super) fn column_bytes(column: &Column) -> usize {
    std::mem::size_of::<Column>()
        + column.name.len()
        + column.qualifier.as_ref().map_or(0, String::len)
}

use super::*;

pub(super) fn name_bytes(name: &str) -> usize {
    name.len() + std::mem::size_of::<(usize, String)>() + 64
}

fn generated(table: &str, column: &str, suffix: usize) -> String {
    let label = if suffix == 0 {
        "not_null".into()
    } else {
        format!("not_null{suffix}")
    };
    generated_object_name(table, column, &label)
}

pub(super) fn choose(
    table: &str,
    column: &str,
    explicit: Option<String>,
    given: &mut BTreeSet<String>,
    used: &mut BTreeSet<String>,
    local: &BTreeMap<usize, String>,
) -> Result<String> {
    if let Some(name) = explicit {
        if name.is_empty() || name.contains('\0') || name.len() > 63 {
            return Err(SqlError::new(
                "0A000",
                "constraint names must contain 1 to 63 bytes and no zero byte",
            ));
        }
        if !given.insert(name.clone()) {
            return Err(SqlError::new(
                "42710",
                format!("constraint \"{name}\" for relation \"{table}\" already exists"),
            ));
        }
        if local.values().any(|existing| existing == &name) {
            return Err(SqlError::new(
                "23505",
                "duplicate key value violates unique constraint \"pg_constraint_conrelid_contypid_conname_index\"",
            ));
        }
        used.insert(name.clone());
        return Ok(name);
    }
    // The catalog is bounded, so at most one more candidate than existing names
    // is needed. PostgreSQL checks the whole schema for generated names.
    for suffix in 0..=used.len() {
        let name = generated(table, column, suffix);
        if used.insert(name.clone()) {
            return Ok(name);
        }
    }
    Err(limit("NOT NULL constraint name capacity exceeded"))
}

impl Table {
    pub(super) fn metadata_bytes(&self) -> usize {
        self.columns.iter().map(column_bytes).sum::<usize>()
            + self.heap.as_deref().map_or(0, heap::Layout::bytes)
            + self.options.as_ref().map_or(0, |opts| {
                std::mem::size_of::<reloptions::Storage>()
                    + (opts.external.len()
                        + opts.plain.len()
                        + opts.main_slots.len()
                        + opts.pglz.len())
                        * size_of::<usize>()
                    + opts
                        .main
                        .iter()
                        .chain(&opts.toast)
                        .map(|s| std::mem::size_of::<String>() + s.len())
                        .sum::<usize>()
            })
            + inheritance::bytes(&self.parents)
            + self
                .attribute_stats
                .iter()
                .map(attribute_stats::Entry::bytes)
                .sum::<usize>()
            + self.inherited_slots.len()
            + self.dropped_slots.len() * 128
            + self.declared_local.len()
            + self
                .null_counts
                .as_ref()
                .map_or(0, |(_, counts)| std::mem::size_of_val(counts.as_slice()))
            + self
                .foreign_keys
                .iter()
                .map(foreign_key::Definition::bytes)
                .sum::<usize>()
            + self.rules.iter().map(rules::Rule::bytes).sum::<usize>()
            + self
                .triggers
                .iter()
                .map(triggers::Definition::bytes)
                .sum::<usize>()
            + self
                .gist_indexes
                .iter()
                .map(|idx| idx.bytes(self.rows.len()))
                .sum::<usize>()
            + self
                .brin_indexes
                .iter()
                .map(brin::Definition::bytes)
                .sum::<usize>()
            + self
                .gin_indexes
                .iter()
                .map(gin_array::Definition::bytes)
                .sum::<usize>()
            + self
                .ordered_indexes
                .iter()
                .map(ordered_index::Definition::bytes)
                .sum::<usize>()
            + self
                .unique_indexes
                .iter()
                .map(index::Definition::bytes)
                .sum::<usize>()
            + self
                .primary_key
                .as_ref()
                .map_or(0, primary_key::Definition::bytes)
            + checks::bytes(&self.checks)
            + self
                .constraint_oids
                .keys()
                .map(|n| relation_identity::entry_bytes(n))
                .sum::<usize>()
            + self
                .not_null_names
                .as_ref()
                .map_or(0, |names| names.values().map(|name| name_bytes(name)).sum())
    }

    pub(super) fn validate_not_null_names(&self) -> Result<()> {
        let invalid = || limit("invalid stored NOT NULL names");
        match (self.not_null_format, &self.not_null_names) {
            (None, None) => Ok(()),
            (Some(1), Some(names)) => {
                let mut seen = BTreeSet::new();
                if names.len() != self.not_null.len()
                    || names.iter().any(|(index, name)| {
                        !self.not_null.contains(index)
                            || *index >= self.columns.len()
                            || name.is_empty()
                            || name.contains('\0')
                            || name.len() > 63
                            || !seen.insert(name)
                    })
                {
                    return Err(invalid());
                }
                Ok(())
            }
            _ => Err(invalid()),
        }
    }
}

impl Catalog {
    pub(super) fn constraint_names(&self) -> BTreeSet<String> {
        self.tables
            .values()
            .filter_map(|table| table.not_null_names.as_ref())
            .flat_map(|names| names.values().cloned())
            .chain(self.tables.values().flat_map(|table| {
                table
                    .checks
                    .keys()
                    .cloned()
                    .chain(table.foreign_keys.iter().map(|fk| fk.name.clone()))
            }))
            .collect()
    }

    pub(super) fn metadata_bytes(&self) -> usize {
        self.tables
            .values()
            .map(Table::metadata_bytes)
            .sum::<usize>()
            + self.foreign.bytes()
            + self.methods.len() * 256
            + self
                .partitions
                .tuple_bounds
                .iter()
                .map(|(n, b)| n.len() + size_of::<String>() + b.bytes())
                .sum::<usize>()
            + self
                .partitions
                .range_offsets
                .iter()
                .map(|(n, m)| {
                    n.len()
                        + size_of::<String>()
                        + std::mem::size_of_val(m)
                        + m.len() * size_of::<(usize, i32)>()
                })
                .sum::<usize>()
            + self
                .partitions
                .text_keys
                .keys()
                .map(|name| name.len() + size_of::<String>() + 1)
                .sum::<usize>()
            + self
                .partitions
                .text_bounds
                .iter()
                .map(|(name, bounds)| {
                    name.len()
                        + size_of::<String>()
                        + std::mem::size_of_val(bounds)
                        + bounds.len() * size_of::<Option<String>>()
                        + bounds.iter().flatten().map(String::len).sum::<usize>()
                })
                .sum::<usize>()
            + self.enum_types().bytes() * 2
            + self.namespaces.bytes() * 2
            + self.spaces.bytes()
            + self.routines.bytes() * 2
            + self.events.bytes()
            + self.hash_classes.len() * 1024
            + self.search.size()
            + self.comment_bytes() * 2
            + self.unpopulated.len() * 32
            + self.view_bytes()
    }

    pub(in super::super) fn migrate_not_null_names(&mut self) -> Result<bool> {
        self.validate()?;
        let mut used = self.constraint_names();
        let mut migrated = false;
        for (name, table) in &mut self.tables {
            if table.not_null_format.is_some() {
                continue;
            }
            let mut names = BTreeMap::new();
            for index in &table.not_null {
                let constraint = choose(
                    name,
                    &table.columns[*index].name,
                    None,
                    &mut BTreeSet::new(),
                    &mut used,
                    &names,
                )?;
                names.insert(*index, constraint);
            }
            table.not_null_names = Some(names);
            table.not_null_format = Some(1);
            migrated = true;
        }
        self.validate()?;
        Ok(migrated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{PreparedStatement, parser, run};

    #[test]
    fn generated_names_balance_bytes_without_splitting_unicode() {
        assert_eq!(
            generated(&format!("nn_{}", "t".repeat(60)), &"c".repeat(63), 0),
            format!("nn_{}_{}_not_null", "t".repeat(24), "c".repeat(26))
        );
        assert_eq!(
            generated(&"é".repeat(30), &"é".repeat(30), 0),
            format!("{}_{}_not_null", "é".repeat(13), "é".repeat(13))
        );
    }

    #[test]
    fn renamed_constraint_invalidates_retained_insert_schema() {
        let mut catalog = Catalog::default();
        run(
            "CREATE TABLE required (id int CONSTRAINT before_name NOT NULL)",
            &mut catalog,
        )
        .unwrap();
        let prepared = PreparedStatement::prepare(
            parser::parse("INSERT INTO required VALUES ($1)").unwrap(),
            &catalog,
            &[],
        )
        .unwrap();
        run("DROP TABLE required", &mut catalog).unwrap();
        run(
            "CREATE TABLE required (id int CONSTRAINT after_name NOT NULL)",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(prepared.revalidate(&catalog).unwrap_err().code, "0A000");
        catalog.validate().unwrap();
    }
}
