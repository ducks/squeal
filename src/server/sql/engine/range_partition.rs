use super::*;

impl Catalog {
    fn range_key(&self, parent: &str) -> Result<usize> {
        let unsupported =
            || SqlError::new("0A000", "range partition routing requires one integer key");
        let [key] = self
            .range_keys
            .get(parent)
            .ok_or_else(unsupported)?
            .as_slice()
        else {
            return Err(unsupported());
        };
        if self.partitions.roots.contains_key(parent) {
            return Err(unsupported());
        }
        self.tables
            .get(parent)
            .ok_or_else(unsupported)?
            .columns
            .iter()
            .position(|c| c.name == *key && matches!(c.ty, Type::Int2 | Type::Int4 | Type::Int8))
            .ok_or_else(unsupported)
    }

    fn check_range(&self, name: &str, parent: &str, lower: i64, upper: i64) -> Result<usize> {
        let key = self.range_key(parent)?;
        if lower >= upper {
            return Err(SqlError::new(
                "42P17",
                "empty range bound specified for partition",
            ));
        }
        for (other, (p, start, end)) in &self.partitions.children {
            if other != name && parent == p && lower < *end && *start < upper {
                return Err(SqlError::new(
                    "42P17",
                    format!("partition \"{name}\" would overlap partition \"{other}\""),
                ));
            }
        }
        Ok(key)
    }
    pub(super) fn add_range_child(
        &mut self,
        name: &str,
        parents: &[String],
        (lower, upper): (i64, i64),
    ) -> Result<()> {
        let [parent] = parents else {
            return Err(limit("missing partition parent"));
        };
        self.check_range(name, parent, lower, upper)?;
        self.partitions
            .children
            .insert(name.into(), (parent.clone(), lower, upper));
        Ok(())
    }
    pub(super) fn validate_range_child(
        &self,
        name: &str,
        parent: &str,
        lower: i64,
        upper: i64,
    ) -> Result<()> {
        let key = self.check_range(name, parent, lower, upper)?;
        let t = self
            .tables
            .get(name)
            .ok_or_else(|| limit("missing range partition"))?;
        if !matches!(t.parents.as_slice(),[p] if p==parent)
            || t.columns
                .iter()
                .map(|c| (&c.name, c.ty))
                .ne(self.tables[parent].columns.iter().map(|c| (&c.name, c.ty)))
            || t.rows.iter().any(
                |row| !matches!(row.get(key),Some(Value::Integer(n)) if (lower..upper).contains(n)),
            )
        {
            return Err(limit("invalid range partition"));
        }
        Ok(())
    }
    pub(super) fn route_rows(&mut self, parent: &str, rows: Vec<Vec<Value>>) -> Result<()> {
        let key = self.range_key(parent)?;
        let routes = self
            .partitions
            .children
            .iter()
            .filter_map(|(name, (p, start, end))| (p == parent).then_some((*start, (*end, name))))
            .collect::<BTreeMap<_, _>>();
        let mut batches = BTreeMap::<&String, Vec<Vec<Value>>>::new();
        for row in rows {
            let missing = || {
                SqlError::new(
                    "23514",
                    format!("no partition of relation \"{parent}\" found for row"),
                )
            };
            let Value::Integer(n) = row[key] else {
                return Err(missing());
            };
            let Some((_, (end, name))) = routes.range(..=n).next_back() else {
                return Err(missing());
            };
            if n >= *end {
                return Err(missing());
            }
            batches.entry(name).or_default().push(row);
        }
        let mut candidate = self.clone();
        for (name, rows) in batches {
            let table = candidate
                .tables
                .get_mut(name)
                .ok_or_else(|| limit("missing range partition"))?;
            if !table.triggers.is_empty() || !table.checks.is_empty() || !table.defaults.is_empty()
            {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported range partition write constraints",
                ));
            }
            if table.rows.len() + rows.len() > MAX_TABLE_ROWS {
                return Err(limit("table row limit exceeded"));
            }
            if let Some(layout) = &mut table.heap {
                layout.append(&table.columns, &rows)
            }
            table.rows.extend(rows);
            table.rebuild_indexes()?;
        }
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }
}
