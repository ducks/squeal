use super::*;

pub(in crate::sql::engine) fn exclude(
    catalog: &mut Catalog,
    table: RelationName,
    spec: crate::sql::parser::GistExclusion,
    context: EvaluationContext,
) -> Result<()> {
    let key = table.name.clone();
    let crate::sql::parser::GistExclusion {
        name,
        column,
        overlap,
        include,
    } = spec;
    let addition = std::iter::once(&column)
        .chain(&overlap)
        .chain(&include)
        .cloned()
        .collect::<Vec<_>>()
        .join("_");
    let columns = std::iter::once(column).chain(include).collect();
    let name = if let Some(name) = name {
        name
    } else {
        (0..=catalog.relation_oids.len())
            .map(|i| {
                let label = if i == 0 {
                    "excl".into()
                } else {
                    format!("excl{i}")
                };
                generated_object_name(&key, &addition, &label)
            })
            .find(|n| !catalog.relation_oids.contains_key(n))
            .ok_or_else(|| limit("constraint name search exhausted"))?
    };
    index::create(
        catalog,
        Some(name.clone()),
        table,
        columns,
        crate::sql::parser::IndexKind::Gist(1, Vec::new(), None, Vec::new(), None),
        context,
    )?;
    let owner = catalog.tables.get_mut(&key).unwrap();
    if owner.constraint_oids.contains_key(&name) {
        return Err(SqlError::new("42710", "duplicate constraint name"));
    }
    let index = owner.gist_indexes.last_mut().unwrap();
    index.overlap = overlap
        .map(|n| {
            owner
                .columns
                .iter()
                .position(|c| c.name == n)
                .ok_or_else(|| SqlError::new("42703", "unknown exclusion column"))
        })
        .transpose()?;
    index.exclusion = true;
    index.invalidate();
    catalog.refresh_constraints(&key)?;
    catalog.validate()
}

impl Definition {
    pub(super) fn validate_exclusion(&self, table: &Table) -> Result<()> {
        let first = table.columns.get(self.column).map(|c| c.ty);
        if self.exclusion
            && (self.partitioned || !matches!(first, Some(Type::Scalar(BoxType) | Type::Int4Range)))
        {
            return Err(SqlError::new("0A000", "unsupported GiST exclusion key"));
        }
        let Some(i) = self.overlap else {
            return Ok(());
        };
        if !self.exclusion
            || first != Some(Type::Int4Range)
            || i == self.column
            || !self.include.is_empty()
            || !matches!(
                table.columns.get(i).map(|c| c.ty),
                Some(Type::Int4Range | Type::Range(_))
            )
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported compound GiST exclusion keys",
            ));
        }
        Ok(())
    }

    pub(in crate::sql::engine) fn recheck(
        &self,
        table: &Table,
        context: EvaluationContext,
    ) -> Result<()> {
        self.tree_with_context(table, context).map(|_| ())
    }

    pub(in crate::sql::engine) fn check_append(
        &self,
        table: &Table,
        start: usize,
        context: EvaluationContext,
    ) -> Result<()> {
        let tree = Tree::build(table, self.column, &[], self.fanout(), false)?;
        self.check_exclusion(table, &tree, start, context)
    }

    pub(super) fn check_exclusion(
        &self,
        table: &Table,
        tree: &Tree,
        start: usize,
        context: EvaluationContext,
    ) -> Result<()> {
        for (slot, row) in table.rows.iter().enumerate().skip(start) {
            self.check_row(table, tree, row, 0..slot, context)?;
        }
        Ok(())
    }

    pub(in crate::sql::engine) fn conflicts(
        &self,
        table: &Table,
        row: &[Value],
        context: EvaluationContext,
    ) -> Result<bool> {
        let tree = self.tree_with_context(table, context)?;
        match self.check_row(table, tree, row, 0..table.rows.len(), context) {
            Ok(()) => Ok(false),
            Err(e) if e.code == "23P01" => Ok(true),
            Err(e) => Err(e),
        }
    }

    // UPDATE visits the original heap in order. Later tuples are still live
    // when this replacement is written, even if they will also be updated.
    // The rebuilt tree checks earlier replacements against the final rows.
    pub(in crate::sql::engine) fn check_update(
        &self,
        table: &Table,
        slot: usize,
        row: &[Value],
        context: EvaluationContext,
    ) -> Result<()> {
        if slot + 1 < table.rows.len() {
            self.check_row(
                table,
                self.tree_with_context(table, context)?,
                row,
                slot + 1..table.rows.len(),
                context,
            )?;
        }
        Ok(())
    }

    fn check_row(
        &self,
        table: &Table,
        tree: &Tree,
        row: &[Value],
        live: std::ops::Range<usize>,
        context: EvaluationContext,
    ) -> Result<()> {
        context.check_timeout()?;
        let value = &row[self.column];
        if *value == Value::Null {
            return Ok(());
        }
        let range = matches!(value, Value::Int4Range(_));
        let bounds = if range {
            let op = if self.overlap.is_some() { "=" } else { "&&" };
            let Some(window) = range::window(op, value)? else {
                return Ok(());
            };
            window
        } else {
            crate::sql::geometry::polygon::bounds(value)?
        };
        if bounds.iter().flatten().any(|v| v.is_nan()) {
            return Err(SqlError::new("0A000", "NaN bounds in exclusion constraint"));
        }
        tree.walk(tree.levels.len() - 1, 0, &bounds, &mut |candidate| {
            context.check_timeout()?;
            if !live.contains(&candidate) {
                return Ok(true);
            }
            let other = &table.rows[candidate];
            if self.overlap.is_some() && *value != other[self.column] {
                return Ok(true);
            }
            let i = self.overlap.unwrap_or(self.column);
            let a = row.get(i).ok_or_else(|| limit("invalid exclusion key"))?;
            let b = other.get(i).ok_or_else(|| limit("invalid exclusion key"))?;
            if *a == Value::Null || *b == Value::Null {
                return Ok(true);
            }
            let conflict = if range {
                crate::sql::ranges::calls::Op::Overlap
                    .evaluate(&[a.clone(), b.clone()], Type::Bool)?
                    == Value::Bool(true)
            } else {
                let old = crate::sql::geometry::polygon::bounds(b)?;
                crate::sql::geometry::polygon::relation("&&", bounds, old)
            };
            if conflict {
                let keys = std::iter::once(self.column).chain(self.overlap);
                let attr = keys
                    .clone()
                    .map(|k| table.columns[k].name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let show = |values: &[Value]| {
                    keys.clone()
                        .filter_map(|k| values[k].wire_with_context(context))
                        .collect::<Vec<_>>()
                        .join(", ")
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
                    show(row),
                    show(other)
                )));
            }
            Ok(true)
        })?;
        Ok(())
    }
}
