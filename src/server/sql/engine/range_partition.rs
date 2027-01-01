use super::*;

impl Catalog {
    pub(super) fn partition_rows<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a Vec<Value>> {
        let extra = if self.partitioned(name) {
            self.descendants(name)
        } else {
            Vec::new()
        };
        self.tables[name].rows.iter().chain(
            extra
                .into_iter()
                .filter(|n| self.partitions.children.contains_key(*n))
                .flat_map(|n| self.tables[n].rows.iter()),
        )
    }

    pub(super) fn inherit_partition_key(
        &mut self,
        name: &str,
        context: EvaluationContext,
    ) -> Result<()> {
        let (parent, ..) = &self.partitions.children[name];
        if self.partitioned(name) && self.partitions.children.contains_key(parent) {
            return Err(SqlError::new(
                "0A000",
                "partition nesting beyond two levels is unsupported",
            ));
        }
        let table = &self.tables[parent];
        let Some(pk) = &table.primary_key else {
            return Ok(());
        };
        if pk.deferred || !pk.include.is_empty() {
            return Err(SqlError::new(
                "0A000",
                "unsupported partition primary key options",
            ));
        }
        let base = pk.name.clone();
        let columns = pk
            .columns
            .iter()
            .map(|&i| table.columns[i].name.clone())
            .collect();
        let relation = RelationName::new(Some("public".into()), name.into());
        let index = self.primary_key_name(&relation, None)?;
        primary_key::add(self, relation, Some(index.clone()), columns, context)?;
        self.partitions.indexes.insert(index, base);
        Ok(())
    }

    fn default_child(&self, parent: &str) -> Option<&String> {
        self.partitions.defaults.iter().find(|n| {
            self.partitions
                .children
                .get(*n)
                .is_some_and(|(p, ..)| p == parent)
        })
    }
    pub(super) fn add_default_child(&mut self, name: &str, parents: &[String]) -> Result<()> {
        let [parent] = parents else {
            return Err(limit("missing default partition parent"));
        };
        self.range_key(parent)?;
        if self.default_child(parent).is_some() {
            return Err(SqlError::new("42P17", "default partition already exists"));
        }
        self.partitions.defaults.insert(name.into());
        self.partitions
            .children
            .insert(name.into(), (parent.clone(), 0, 0));
        Ok(())
    }
    fn partition_value(&self, parent: &str, value: Option<&Value>) -> Option<i64> {
        let Value::Integer(n) = value? else {
            return None;
        };
        match self.partitions.divisors.get(parent) {
            Some(&d) => n.checked_rem(i64::from(d)),
            None => Some(*n),
        }
    }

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
            if other != name
                && parent == p
                && !self.partitions.defaults.contains(other)
                && lower < *end
                && *start < upper
            {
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
        let key = self.check_range(name, parent, lower, upper)?;
        if let Some(default) = self.default_child(parent) {
            if self.tables[default].rows.iter().any(|r| {
                self.partition_value(parent, r.get(key))
                    .is_some_and(|n| (lower..upper).contains(&n))
            }) {
                return Err(SqlError::new(
                    "23514",
                    format!(
                        "updated partition constraint for default partition \"{default}\" would be violated by some row"
                    ),
                ));
            }
        }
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
        let default = self.partitions.defaults.contains(name);
        let key = if default {
            if self.default_child(parent).is_none_or(|d| d != name) || self.partitioned(name) {
                return Err(limit("invalid default partition"));
            }
            self.range_key(parent)?
        } else {
            self.check_range(name, parent, lower, upper)?
        };
        let t = self
            .tables
            .get(name)
            .ok_or_else(|| limit("missing range partition"))?;
        let root_table = &self.tables[parent];
        let physical = |i: usize| t.inherited_slots.get(i).map_or(i, |&n| usize::from(n));
        let key = physical(key);
        if !t.inherited_slots.is_empty() {
            // Foreign-key scans still consume parent ordinals directly.
            let root_oid = self.relation_oids.get(parent);
            if !root_table.foreign_keys.is_empty()
                || self.tables.values().any(|other| {
                    other
                        .foreign_keys
                        .iter()
                        .any(|fk| Some(&fk.parent) == root_oid)
                })
            {
                return Err(SqlError::new(
                    "0A000",
                    "foreign keys on reordered partitions are unsupported",
                ));
            }
        }
        if let Some((root, start, end)) = self.partitions.children.get(parent) {
            let root_key = physical(self.range_key(root)?);
            if self.partitioned(name)
                || t.rows.iter().any(|row| {
                    self.partition_value(root, row.get(root_key))
                        .is_none_or(|n| !(*start..*end).contains(&n))
                })
            {
                return Err(limit("invalid nested partition"));
            }
        }
        if !matches!(t.parents.as_slice(),[p] if p==parent)
            || t.columns.len() != root_table.columns.len()
            || root_table.columns.iter().enumerate().any(|(i, c)| {
                t.columns
                    .get(physical(i))
                    .is_none_or(|leaf| leaf.name != c.name || leaf.ty != c.ty)
            })
            || t.rows.iter().any(|row| {
                if default {
                    self.partitions.children.values().any(|(p, start, end)| {
                        p == parent
                            && self
                                .partition_value(parent, row.get(key))
                                .is_some_and(|n| (*start..*end).contains(&n))
                    })
                } else {
                    self.partition_value(parent, row.get(key))
                        .is_none_or(|n| !(lower..upper).contains(&n))
                }
            })
        {
            return Err(limit("invalid range partition"));
        }
        Ok(())
    }
    pub(super) fn route_rows(
        &mut self,
        parent: &str,
        rows: Vec<Vec<Value>>,
        context: EvaluationContext,
        returning: bool,
    ) -> Result<usize> {
        let mut inserted = 0;
        let key = self.range_key(parent)?;
        let routes = self
            .partitions
            .children
            .iter()
            .filter_map(|(name, (p, start, end))| {
                (p == parent && !self.partitions.defaults.contains(name))
                    .then_some((*start, (*end, name)))
            })
            .collect::<BTreeMap<_, _>>();
        let mut batches = BTreeMap::<&String, Vec<Vec<Value>>>::new();
        for row in rows {
            let missing = || {
                SqlError::new(
                    "23514",
                    format!("no partition of relation \"{parent}\" found for row"),
                )
            };
            let name = match self.partition_value(parent, row.get(key)) {
                Some(n) => routes
                    .range(..=n)
                    .next_back()
                    .and_then(|(_, (end, name))| (n < *end).then_some(*name)),
                _ => None,
            }
            .or_else(|| self.default_child(parent))
            .ok_or_else(missing)?;
            let leaf = &self.tables[name];
            let row = if leaf.inherited_slots.is_empty() {
                row
            } else {
                let mut physical = vec![Value::Null; row.len()];
                for (&slot, value) in leaf.inherited_slots.iter().zip(row) {
                    physical[usize::from(slot)] = value;
                }
                physical
            };
            if !leaf.triggers.is_empty() {
                if returning || triggers::has_after(leaf) || self.partitioned(name) {
                    return Err(SqlError::new(
                        "0A000",
                        "partition triggers require a leaf BEFORE INSERT without RETURNING",
                    ));
                }
                if !triggers::retain(self, leaf, &row, context, None, "INSERT", false)? {
                    continue;
                }
            }
            batches.entry(name).or_default().push(row);
        }
        let mut candidate = self.clone();
        for (name, rows) in batches {
            if candidate.partitioned(name) {
                inserted += candidate.route_rows(name, rows, context, returning)?;
                continue;
            }
            let table = candidate
                .tables
                .get_mut(name)
                .ok_or_else(|| limit("missing range partition"))?;
            if !table.checks.is_empty()
                || !table
                    .defaults
                    .values()
                    .all(defaults::StoredDefault::plain_random)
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
            inserted += rows.len();
            table.rows.extend(rows);
            table.rebuild_indexes()?;
        }
        candidate.validate()?;
        *self = candidate;
        Ok(inserted)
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
        let mut slots = Vec::with_capacity(root.columns.len());
        for (i, col) in root.columns.iter().enumerate() {
            let slot = leaf
                .columns
                .iter()
                .position(|c| c.name == col.name && c.ty == col.ty)
                .ok_or_else(|| SqlError::new("42804", "incompatible partition column"))?;
            if root.not_null.contains(&i) && !leaf.not_null.contains(&slot) {
                return Err(SqlError::new(
                    "42804",
                    "partition column must be marked NOT NULL",
                ));
            }
            slots.push(slot as u8);
        }
        if slots.iter().enumerate().any(|(i, &n)| i != usize::from(n)) {
            staged.tables.get_mut(&child.name).unwrap().inherited_slots = slots;
        }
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
