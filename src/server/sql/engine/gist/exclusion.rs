use super::*;

pub(in crate::sql::engine) fn exclude(
    catalog: &mut Catalog,
    table: RelationName,
    columns: Vec<String>,
    context: EvaluationContext,
) -> Result<()> {
    let key = table.name.clone();
    let addition = columns.join("_");
    let name = (0..=catalog.relation_oids.len())
        .map(|i| {
            let label = if i == 0 {
                "excl".into()
            } else {
                format!("excl{i}")
            };
            generated_object_name(&key, &addition, &label)
        })
        .find(|n| !catalog.relation_oids.contains_key(n))
        .ok_or_else(|| limit("constraint name search exhausted"))?;
    index::create(
        catalog,
        Some(name.clone()),
        table,
        columns,
        crate::sql::parser::IndexKind::Gist,
        context,
    )?;
    let owner = catalog.tables.get_mut(&key).unwrap();
    if owner.constraint_oids.contains_key(&name) {
        return Err(SqlError::new("42710", "duplicate constraint name"));
    }
    let index = owner.gist_indexes.last_mut().unwrap();
    index.exclusion = true;
    index.invalidate();
    catalog.refresh_constraints(&key)?;
    catalog.validate()
}

impl Definition {
    pub(in crate::sql::engine) fn check_append(&self, table: &Table) -> Result<()> {
        let tree = Tree::build(table, self.column, &[])?;
        self.check_exclusion(table, &tree)
    }

    pub(super) fn check_exclusion(&self, table: &Table, tree: &Tree) -> Result<()> {
        let attr = &table.columns[self.column].name;
        for (slot, row) in table.rows.iter().enumerate() {
            let value = &row[self.column];
            if *value == Value::Null {
                continue;
            }
            let bounds = crate::sql::geometry::polygon::bounds(value)?;
            if bounds.iter().flatten().any(|v| v.is_nan()) {
                return Err(SqlError::new("0A000", "NaN bounds in exclusion constraint"));
            }
            tree.walk(tree.levels.len() - 1, 0, &bounds, &mut |candidate| {
                if candidate >= slot {
                    return Ok(true);
                }
                let other = &table.rows[candidate][self.column];
                let old = crate::sql::geometry::polygon::bounds(other)?;
                if crate::sql::geometry::polygon::relation("&&", bounds, old) {
                    let (Value::Scalar(BoxType, a), Value::Scalar(BoxType, b)) = (value, other)
                    else {
                        return Err(limit("invalid exclusion key"));
                    };
                    return Err(SqlError::new(
                        "23P01",
                        format!(
                            "conflicting key value violates exclusion constraint \"{}\"",
                            self.name
                        ),
                    )
                    .detail(format!(
                        "Key ({attr})=({}) conflicts with existing key ({attr})=({}).",
                        a, b
                    )));
                }
                Ok(true)
            })?;
        }
        Ok(())
    }
}
