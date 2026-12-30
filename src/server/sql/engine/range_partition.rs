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
        if self.partitions.lists.contains(parent) && lower.checked_add(1) != Some(upper) {
            return Err(limit("invalid list bound"));
        }
        if self.tables[parent].columns[key].ty == Type::Int8 && upper == i64::MAX {
            return Err(SqlError::new(
                "0A000",
                "unbounded bigint partition endpoints are unsupported",
            ));
        }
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
        list: bool,
    ) -> Result<()> {
        let [parent] = parents else {
            return Err(limit("missing partition parent"));
        };
        if list != self.partitions.lists.contains(parent) {
            return Err(SqlError::new(
                "42P17",
                "partition bound is incompatible with partitioning method",
            ));
        }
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
        if let Some((root, start, end)) = self.partitions.children.get(parent) {
            let root_key = self.range_key(root)?;
            if !self.partitions.lists.contains(parent)||self.partitioned(name)||t.rows.iter().any(|row|!matches!(row.get(root_key),Some(Value::Integer(n)) if (start..end).contains(&n))){return Err(limit("invalid nested partition"));}
        }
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
            if candidate.partitioned(name) {
                candidate.route_rows(name, rows)?;
                continue;
            }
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
                layout.append(&table.columns, &rows, table.options.as_deref())
            }
            table.rows.extend(rows);
            table.rebuild_indexes()?;
        }
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }
}

impl Catalog {
    pub(super) fn attach_list(
        &mut self,
        parent: RelationName,
        child: RelationName,
        value: i64,
        context: EvaluationContext,
    ) -> Result<Output> {
        require_writable_with_path(&parent, context.search_path, "table")?;
        require_writable_with_path(&child, context.search_path, "table")?;
        let root = table_with_path(self, &parent, context.search_path)?;
        let leaf = table_with_path(self, &child, context.search_path)?;
        if child.name == parent.name
            || self.partitioned(&child.name)
            || !leaf.parents.is_empty()
            || self.has_children(&child.name)
            || root.index_names().next().is_some()
            || !root.checks.is_empty()
            || !root.not_null.is_subset(&leaf.not_null)
        {
            return Err(SqlError::new(
                "0A000",
                "expected a compatible standalone leaf and an unindexed parent",
            ));
        }
        let upper = value
            .checked_add(1)
            .ok_or_else(|| SqlError::new("22003", "list bound exceeds supported range"))?;
        let mut staged = self.clone();
        let parents = vec![parent.name];
        staged.tables.get_mut(&child.name).unwrap().parents = parents.clone();
        staged.add_range_child(&child.name, &parents, (value, upper), true)?;
        staged
            .validate_range_child(&child.name, &parents[0], value, upper)
            .map_err(|_| SqlError::new("23514", "partition constraint is violated by some row"))?;
        staged.column_catalogs = Default::default();
        staged.validate()?;
        *self = staged;
        Ok(Output::command("ALTER TABLE"))
    }
}
