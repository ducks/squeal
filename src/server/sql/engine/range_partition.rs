use super::*;

// Routing descends recursively. Bound the number of partitioning keys on
// every root-to-leaf path, including paths restored from disk.
const MAX_LEVELS: usize = 8;

enum PartitionKey {
    Record(Vec<usize>),
    Scalar(usize),
    Tuple(tuple_range::TupleKey),
}

struct PathBound<'a> {
    child: &'a str,
    parent: &'a str,
    key: PartitionKey,
    lower: i64,
    upper: i64,
}

impl Catalog {
    pub(super) fn expand_partitions(&self, root: &str, targets: &mut BTreeSet<String>) {
        let mut stack = vec![root.to_owned()];
        while let Some(parent) = stack.pop() {
            for (child, (p, ..)) in &self.partitions.children {
                if p == &parent && targets.insert(child.clone()) {
                    stack.push(child.clone());
                }
            }
        }
    }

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
        if !self.partitions.roots.contains_key(parent) {
            self.partition_path(name)?;
        }
        let table = &self.tables[parent];
        if table
            .unique_indexes
            .iter()
            .any(|key| !key.simple_partition_key())
        {
            return Err(SqlError::new(
                "0A000",
                "only simple unique keys can be inherited",
            ));
        }
        let inherited = table
            .unique_indexes
            .iter()
            .map(|key| {
                (
                    key.name.clone(),
                    key.constraint,
                    key.columns
                        .iter()
                        .map(|&slot| table.columns[slot].name.clone())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        let parent = parent.clone();
        for (base, constraint, columns) in inherited {
            let relation = RelationName::new(Some("public".into()), name.into());
            let child = &self.tables[name];
            let existing = child.unique_indexes.iter().find(|key| {
                key.simple_partition_key()
                    && key.constraint == constraint
                    && !self.partitions.indexes.contains_key(&key.name)
                    && !child
                        .constraint_oids
                        .get(&key.name)
                        .is_some_and(|c| c.deferrable)
                    && key
                        .columns
                        .iter()
                        .map(|&slot| &child.columns[slot].name)
                        .eq(columns.iter())
            });
            if let Some(key) = existing {
                self.partitions.indexes.insert(key.name.clone(), base);
                continue;
            }
            if constraint.is_some() {
                table_key::add(
                    self,
                    relation,
                    crate::sql::parser::TableKey {
                        columns,
                        name: None,
                        primary: false,
                        deferrable: false,
                        exclusion: false,
                        using_index: None,
                        drop_constraint: None,
                        position: None,
                        include: Vec::new(),
                    },
                    context,
                )?;
            } else {
                index::create(
                    self,
                    None,
                    relation,
                    columns,
                    table_key::unique_index(0),
                    context,
                )?;
            }
            let index = self.tables[name]
                .unique_indexes
                .last()
                .expect("newly added partition key");
            self.partitions.indexes.insert(index.name.clone(), base);
        }
        let table = &self.tables[&parent];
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

    pub(super) fn default_child(&self, parent: &str) -> Option<&String> {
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
        if self.partitions.row_keys.contains_key(parent) {
            self.row_slots(parent, parent)?;
        } else if self.tuple_range(parent) {
            self.tuple_key(parent)?;
        } else {
            self.range_key(parent)?;
        }
        if self.default_child(parent).is_some() {
            return Err(SqlError::new("42P17", "default partition already exists"));
        }
        self.partitions.defaults.insert(name.into());
        self.partitions
            .children
            .insert(name.into(), (parent.clone(), 0, 0));
        Ok(())
    }
    fn partition_value(&self, parent: &str, value: &Value) -> Result<Option<i64>> {
        let Value::Integer(n) = value else {
            return Ok(None);
        };
        if let Some(expr) = self
            .partitions
            .range_offsets
            .get(parent)
            .and_then(|expressions| expressions.get(&0))
        {
            return expr.evaluate(*n).map(Some);
        }
        Ok(match self.partitions.divisors.get(parent) {
            Some(&d) => n.checked_rem(i64::from(d)),
            None => Some(*n),
        })
    }

    fn text_value(&self, parent: &str, value: &Value) -> Option<String> {
        match value {
            Value::Text(s) if self.partitions.text_keys[parent] => Some(s.to_ascii_lowercase()),
            Value::Bool(b) => Some(b.to_string()),
            Value::Text(s)
            | Value::Scalar(
                crate::sql::discovery::Kind::Bpchar | crate::sql::discovery::Kind::Money,
                s,
            ) => Some(s.clone()),
            _ => None,
        }
    }

    fn text_child(&self, parent: &str, value: &Value) -> Option<&String> {
        let key = self.text_value(parent, value);
        self.partitions
            .text_bounds
            .iter()
            .find_map(|(child, bounds)| {
                (self
                    .partitions
                    .children
                    .get(child)
                    .is_some_and(|(p, ..)| p == parent)
                    && bounds.contains(&key))
                .then_some(child)
            })
            .or_else(|| self.default_child(parent))
    }

    fn check_text_bounds(&self, name: &str, parent: &str, bounds: &[Option<String>]) -> Result<()> {
        // A NULL-only LIST bound carries no typed scalar values.
        let null_only = self.partitions.lists.contains(parent) && bounds == [None];
        if !null_only
            && !self.partitions.text_keys.contains_key(parent)
            && !self.partitions.row_keys.contains_key(parent)
            || bounds.is_empty()
        {
            return Err(SqlError::new(
                "0A000",
                "text bounds require a text list partition key",
            ));
        }
        if self.partitions.row_keys.contains_key(parent) {
            let slots = self.row_slots(parent, parent)?;
            for v in bounds.iter().flatten() {
                if partition_row::input(v, slots.len())? != *v {
                    return Err(limit("invalid stored row partition bound"));
                }
            }
        } else if let Type::Varchar(len) = self.tables[parent].columns[self.range_key(parent)?].ty {
            if bounds
                .iter()
                .flatten()
                .any(|v| !crate::sql::varchar::valid(v, len))
            {
                return Err(limit("invalid varchar partition bound"));
            }
        } else if let Type::Character(width) =
            self.tables[parent].columns[self.range_key(parent)?].ty
        {
            if bounds
                .iter()
                .flatten()
                .any(|v| v.chars().count() != width as usize)
            {
                return Err(limit("invalid character list bound"));
            }
        }
        let unique: BTreeSet<_> = bounds.iter().collect();
        if unique.len() != bounds.len() {
            return Err(limit("duplicate stored text list bound"));
        }
        for (other, existing) in &self.partitions.text_bounds {
            if other != name
                && self
                    .partitions
                    .children
                    .get(other)
                    .is_some_and(|(p, ..)| p == parent)
                && existing.iter().any(|value| unique.contains(value))
            {
                return Err(SqlError::new(
                    "42P17",
                    format!(r#"partition "{name}" would overlap partition "{other}""#),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn add_text_child(
        &mut self,
        name: &str,
        parents: &[String],
        values: &[Option<String>],
    ) -> Result<()> {
        let [parent] = parents else {
            return Err(limit("missing partition parent"));
        };
        let ty = if self.partitions.row_keys.contains_key(parent) {
            Type::Record
        } else {
            self.tables[parent].columns[self.range_key(parent)?].ty
        };
        let mut seen = BTreeSet::new();
        let mut bounds = Vec::new();
        let mut bytes = 0;
        for value in values {
            let bound = match (ty, value) {
                (Type::Varchar(len), Some(raw)) => {
                    Some(crate::sql::varchar::input(raw.clone(), len, false)?)
                }
                (Type::Bool, Some(raw)) => {
                    let Value::Bool(b) = crate::sql::types::cast(
                        Value::Text(raw.clone()),
                        Type::Unknown,
                        Type::Bool,
                    )?
                    else {
                        return Err(limit("invalid boolean bound"));
                    };
                    Some(b.to_string())
                }
                (Type::Scalar(crate::sql::discovery::Kind::Money), Some(raw)) => Some(
                    crate::sql::address_money::parse(crate::sql::discovery::Kind::Money, raw)?,
                ),
                (Type::Record, Some(raw)) => {
                    Some(partition_row::input(raw, self.range_keys[parent].len())?)
                }
                (Type::Character(width), Some(value)) => {
                    bytes = write::budget(bytes, width as usize + value.len())?;
                    let Value::Scalar(_, s) =
                        crate::sql::varchar::character(value.clone(), width, false)?
                    else {
                        unreachable!()
                    };
                    Some(s)
                }
                _ => value.clone(),
            };
            if seen.insert(bound.clone()) {
                bounds.push(bound);
            }
        }
        self.check_text_bounds(name, parent, &bounds)?;
        if let Some(default) = self.default_child(parent) {
            let overlaps = if ty == Type::Record {
                let mut hit = false;
                for n in std::iter::once(default.as_str()).chain(self.descendants(default)) {
                    let slots = self.row_slots(parent, n)?;
                    for row in &self.tables[n].rows {
                        if bounds.contains(&Some(partition_row::value(&slots, row)?)) {
                            hit = true;
                            break;
                        }
                    }
                }
                hit
            } else {
                self.default_matches(parent, default, |value| {
                    Ok(if self.partitions.text_keys.contains_key(parent) {
                        bounds.contains(&self.text_value(parent, value))
                    } else {
                        *value == Value::Null
                    })
                })?
            };
            if overlaps {
                return Err(SqlError::new(
                    "23514",
                    format!(
                        r#"updated partition constraint for default partition "{default}" would be violated by some row"#
                    ),
                ));
            }
        }
        self.partitions.text_bounds.insert(name.into(), bounds);
        self.partitions
            .children
            .insert(name.into(), (parent.clone(), 0, 0));
        Ok(())
    }

    fn scalar_slot(&self, parent: &str, table: &Table) -> Result<usize> {
        let key = &self
            .tables
            .get(parent)
            .ok_or_else(|| limit("missing range parent"))?
            .columns[self.range_key(parent)?];
        table
            .columns
            .iter()
            .position(|c| c.name == key.name && c.ty == key.ty)
            .ok_or_else(|| limit("missing inherited partition key"))
    }

    fn default_matches(
        &self,
        parent: &str,
        default: &str,
        matches: impl Fn(&Value) -> Result<bool>,
    ) -> Result<bool> {
        for name in std::iter::once(default).chain(self.descendants(default)) {
            let table = &self.tables[name];
            let slot = self.scalar_slot(parent, table)?;
            for row in &table.rows {
                if matches(&row[slot])? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn partition_path<'a>(&'a self, name: &'a str) -> Result<Vec<PathBound<'a>>> {
        let table = self
            .tables
            .get(name)
            .ok_or_else(|| limit("missing range partition"))?;
        let mut child = name;
        let mut path = Vec::new();
        while let Some((parent, lower, upper)) = self.partitions.children.get(child) {
            if path.len() + usize::from(self.partitioned(name)) >= MAX_LEVELS {
                return Err(limit("partition nesting limit exceeded"));
            }
            // Each ancestor may use a different column order. Bind its key
            // directly against the physical layout of the checked row.
            let key = if self.partitions.row_keys.contains_key(parent) {
                PartitionKey::Record(self.row_slots(parent, name)?)
            } else if self.tuple_range(parent) {
                PartitionKey::Tuple(self.tuple_key_for(parent, name)?)
            } else {
                PartitionKey::Scalar(self.scalar_slot(parent, table)?)
            };
            path.push(PathBound {
                child,
                parent,
                key,
                lower: *lower,
                upper: *upper,
            });
            child = parent;
        }
        Ok(path)
    }

    fn matches_path(&self, path: &[PathBound<'_>], row: &[Value]) -> Result<bool> {
        for bound in path.iter().rev() {
            let parent = bound.parent;
            let valid = match &bound.key {
                PartitionKey::Record(slots) => self
                    .row_child(parent, &partition_row::value(slots, row)?)
                    .is_some_and(|n| n == bound.child),
                PartitionKey::Tuple(key) => self
                    .tuple_child(parent, &key.evaluate(row)?)
                    .is_some_and(|n| n == bound.child),
                PartitionKey::Scalar(slot) => {
                    let value = row
                        .get(*slot)
                        .ok_or_else(|| limit("invalid partition row"))?;
                    if self.partitions.text_keys.contains_key(parent) || *value == Value::Null {
                        self.text_child(parent, value)
                            .is_some_and(|n| n == bound.child)
                    } else {
                        let key = self.partition_value(parent, value)?;
                        if self.partitions.defaults.contains(bound.child) {
                            !self.partitions.children.values().any(|(p, lo, hi)| {
                                p == parent && key.is_some_and(|n| (*lo..*hi).contains(&n))
                            })
                        } else {
                            key.is_some_and(|n| (bound.lower..bound.upper).contains(&n))
                        }
                    }
                }
            };
            if !valid {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn check_partition_leaf(&self, name: &str, row: &[Value]) -> Result<()> {
        let Some((parent, ..)) = self.partitions.children.get(name) else {
            return Ok(());
        };
        let valid = if let Some(hash) = self.hash_router(parent)? {
            hash.child(row)?.is_some_and(|n| n == name)
        } else {
            self.matches_path(&self.partition_path(name)?, row)?
        };
        if !valid {
            return Err(SqlError::new(
                "23514",
                format!(r#"new row for relation "{name}" violates partition constraint"#),
            )
            .detail(checks::failing_row(row)));
        }
        Ok(())
    }

    pub(super) fn range_key(&self, parent: &str) -> Result<usize> {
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
            .position(|c| {
                c.name == *key
                    && if self.partitions.text_keys.contains_key(parent) {
                        c.ty == Type::Text
                            || !self.partitions.text_keys[parent]
                                && matches!(
                                    c.ty,
                                    Type::Varchar(_)
                                        | Type::Character(_)
                                        | Type::Bool
                                        | Type::Scalar(crate::sql::discovery::Kind::Money)
                                )
                    } else {
                        matches!(c.ty, Type::Int2 | Type::Int4 | Type::Int8)
                    }
            })
            .ok_or_else(unsupported)
    }

    fn check_range(&self, name: &str, parent: &str, lower: i64, upper: i64) -> Result<usize> {
        let key = self.range_key(parent)?;
        if self.partitions.text_keys.contains_key(parent) {
            return Err(SqlError::new(
                "0A000",
                "integer bounds on text partitions are unsupported",
            ));
        }
        if self.partitions.lists.contains(parent) && upper.abs_diff(lower) > 128 {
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
                && !self.partitions.text_bounds.contains_key(other)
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
        if self.tuple_range(parent) {
            use crate::sql::parser::{RangeDatum as Datum, TupleBound};
            return self.add_tuple_child(
                name,
                parents,
                TupleBound {
                    lower: vec![if lower == i64::MIN {
                        Datum::Min
                    } else {
                        Datum::Integer(lower)
                    }],
                    upper: vec![if upper == i64::MAX {
                        Datum::Max
                    } else {
                        Datum::Integer(upper)
                    }],
                },
            );
        }
        self.check_range(name, parent, lower, upper)?;
        if let Some(default) = self.default_child(parent) {
            if self.default_matches(parent, default, |value| {
                Ok(self
                    .partition_value(parent, value)?
                    .is_some_and(|n| (lower..upper).contains(&n)))
            })? {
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
        if self.tuple_range(parent) {
            self.validate_tuple_child(name, parent)?;
        } else if self.partitions.defaults.contains(name) {
            if self.default_child(parent).is_none_or(|d| d != name) {
                return Err(limit("invalid default partition"));
            }
        } else if let Some(bounds) = self.partitions.text_bounds.get(name) {
            self.check_text_bounds(name, parent, bounds)?;
        } else {
            self.check_range(name, parent, lower, upper)?;
        }
        let path = self.partition_path(name)?;
        let t = self
            .tables
            .get(name)
            .ok_or_else(|| limit("missing range partition"))?;
        let root_table = &self.tables[parent];
        let physical = |i: usize| t.inherited_slots.get(i).map_or(i, |&n| usize::from(n));
        if self.partitioned(name) && !t.rows.is_empty() {
            return Err(limit("invalid intermediate partition"));
        }
        if !t.inherited_slots.is_empty() {
            // Foreign-key scans still consume parent ordinals directly.
            if path.iter().any(|bound| {
                let oid = self.relation_oids.get(bound.parent);
                !self.tables[bound.parent].foreign_keys.is_empty()
                    || self
                        .tables
                        .values()
                        .any(|other| other.foreign_keys.iter().any(|fk| Some(&fk.parent) == oid))
            }) {
                return Err(SqlError::new(
                    "0A000",
                    "foreign keys on reordered partitions are unsupported",
                ));
            }
        }
        if !matches!(t.parents.as_slice(),[p] if p==parent)
            || t.columns.len() != root_table.columns.len()
            || root_table.columns.iter().enumerate().any(|(i, c)| {
                t.columns
                    .get(physical(i))
                    .is_none_or(|leaf| leaf.name != c.name || leaf.ty != c.ty)
            })
        {
            return Err(limit("invalid range partition"));
        }
        for row in t.rows.iter() {
            if !self.matches_path(&path, row)? {
                return Err(limit("invalid range partition"));
            }
        }
        Ok(())
    }
    fn router<'a>(
        &'a self,
        parent: &'a str,
        role: Option<u32>,
    ) -> Result<impl Fn(&[Value]) -> Result<&'a String>> {
        let tuple = self
            .tuple_range(parent)
            .then(|| self.tuple_key(parent))
            .transpose()?;
        let hash = self.hash_router(parent)?;
        let slots = self
            .partitions
            .row_keys
            .contains_key(parent)
            .then(|| self.row_slots(parent, parent))
            .transpose()?;
        let key = if tuple.is_none() && hash.is_none() && slots.is_none() {
            Some(self.range_key(parent)?)
        } else {
            None
        };
        let routes = self
            .partitions
            .children
            .iter()
            .filter_map(|(name, (p, start, end))| {
                (p == parent
                    && !self.partitions.defaults.contains(name)
                    && !self.partitions.text_bounds.contains_key(name))
                .then_some((*start, (*end, name)))
            })
            .collect::<BTreeMap<_, _>>();
        Ok(move |row: &[Value]| {
            let name = if let Some(slots) = &slots {
                let value = partition_row::value(slots, row)?;
                self.row_child(parent, &value)
                    .ok_or_else(|| self.missing_partition(parent, &[Value::Text(value)], role))?
            } else if let Some(hash) = &hash {
                hash.child(row)?
                    .ok_or_else(|| self.missing_partition(parent, &hash.values(row), role))?
            } else if let Some(tuple) = &tuple {
                let values = tuple.evaluate(row)?;
                self.tuple_child(parent, &values)
                    .ok_or_else(|| self.missing_partition(parent, &values, role))?
            } else {
                let key = key.expect("scalar partition key");
                if self.partitions.text_keys.contains_key(parent) || row[key] == Value::Null {
                    self.text_child(parent, &row[key]).ok_or_else(|| {
                        let value = self.text_value(parent, &row[key]).map(Value::Text);
                        self.missing_partition(parent, &[value.unwrap_or(Value::Null)], role)
                    })?
                } else {
                    let value = self.partition_value(parent, &row[key])?;
                    value
                        .and_then(|n| {
                            routes
                                .range(..=n)
                                .next_back()
                                .and_then(|(_, (end, name))| (n < *end).then_some(*name))
                        })
                        .or_else(|| self.default_child(parent))
                        .ok_or_else(|| {
                            self.missing_partition(
                                parent,
                                &[value.map_or(Value::Null, Value::Integer)],
                                role,
                            )
                        })?
                }
            };
            Ok(name)
        })
    }

    fn partition_row(leaf: &Table, row: Vec<Value>) -> Vec<Value> {
        if leaf.inherited_slots.is_empty() {
            row
        } else {
            let mut physical = vec![Value::Null; row.len()];
            for (&slot, value) in leaf.inherited_slots.iter().zip(row) {
                physical[usize::from(slot)] = value;
            }
            physical
        }
    }

    pub(super) fn conflict_destination(
        &self,
        target: &str,
        mut row: Vec<Value>,
        role: Option<u32>,
    ) -> Result<(String, Vec<Value>)> {
        let mut parent = target;
        while self.partitioned(parent) {
            let name = self.router(parent, role)?(&row)?;
            let leaf = &self.tables[name];
            if !leaf.triggers.is_empty() || !leaf.rules.is_empty() {
                return Err(SqlError::new(
                    "0A000",
                    "routed ON CONFLICT with partition triggers or rules is unsupported",
                ));
            }
            row = Self::partition_row(leaf, row);
            parent = name;
        }
        Ok((parent.to_owned(), row))
    }

    pub(super) fn route_rows(
        &mut self,
        target: (&str, &[usize]),
        parent: &str,
        rows: Vec<Vec<Value>>,
        context: EvaluationContext,
        returning: bool,
        reads_row: bool,
    ) -> Result<(usize, Vec<u32>)> {
        let mut inserted = 0;
        // Rows are grouped by child for writes. Remember the original order
        // for RETURNING, including when the destination is several edges away.
        let mut destinations = if returning {
            vec![0; rows.len()]
        } else {
            Vec::new()
        };
        let route = self.router(parent, context.role_oid)?;
        let mut plans = BTreeMap::new();
        let mut triggered_bytes = 0;
        let mut batches = BTreeMap::<&String, (Vec<usize>, Vec<Vec<Value>>)>::new();
        for (position, row) in rows.into_iter().enumerate() {
            let name = route(&row)?;
            let leaf = &self.tables[name];
            let mut row = Self::partition_row(leaf, row);
            if !leaf.triggers.is_empty() {
                if reads_row || triggers::has_after(leaf) || self.partitioned(name) {
                    return Err(SqlError::new(
                        "0A000",
                        "partition triggers require a leaf BEFORE INSERT without row-dependent RETURNING",
                    ));
                }
                if !triggers::retain(self, leaf, &mut row, context, None, "INSERT", false)? {
                    continue;
                }
            }
            if !self.partitioned(name) {
                let violation = if let Some(&i) =
                    leaf.not_null.iter().find(|&&i| row[i] == Value::Null)
                {
                    Some(SqlError::new(
                        "23502",
                        format!(
                            r#"null value in column "{}" of relation "{name}" violates not-null constraint"#,
                            leaf.columns[i].name
                        ),
                    ))
                } else if !leaf.checks.is_empty() {
                    let plan = match plans.entry(name) {
                        std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                        std::collections::btree_map::Entry::Vacant(e) => {
                            e.insert(checks::active(leaf, self)?)
                        }
                    };
                    checks::enforce(plan, &row, name).err()
                } else {
                    None
                };
                let violation = if violation.is_none() && !leaf.triggers.is_empty() {
                    for value in &row {
                        triggered_bytes = write::catalog_budget(triggered_bytes, value.bytes())?;
                    }
                    self.check_partition_leaf(name, &row).err()
                } else {
                    violation
                };
                if let Some(error) = violation {
                    if !matches!(error.code, "23514" | "23502") {
                        return Err(error);
                    }
                    // The diagnostic names the leaf but prints the target layout.
                    let displayed = self.tables[target.0]
                        .columns
                        .iter()
                        .map(|col| {
                            let j = leaf
                                .columns
                                .iter()
                                .position(|c| c.name == col.name)
                                .ok_or_else(|| limit("missing inherited partition column"))?;
                            Ok(row[j].clone())
                        })
                        .collect::<Result<Vec<_>>>()?;
                    let mut error = error;
                    error.detail =
                        self.insert_detail(target.0, context.role_oid, target.1, &displayed);
                    return Err(error);
                }
            }
            let (positions, batch) = batches.entry(name).or_default();
            if returning {
                if self.partitioned(name) {
                    positions.push(position);
                } else {
                    destinations[position] = self.relation_oids[name];
                }
            }
            batch.push(row);
        }
        drop(route);
        let mut candidate = self.clone();
        for (name, (positions, rows)) in batches {
            if candidate.partitioned(name) {
                let (count, oids) =
                    candidate.route_rows(target, name, rows, context, returning, reads_row)?;
                inserted += count;
                for (position, oid) in positions.into_iter().zip(oids) {
                    destinations[position] = oid;
                }
                continue;
            }
            let table = candidate
                .tables
                .get_mut(name)
                .ok_or_else(|| limit("missing range partition"))?;
            if !table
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
        Ok((inserted, destinations))
    }
}

impl Catalog {
    pub(super) fn detach_partition(
        &mut self,
        parent: RelationName,
        child: RelationName,
        context: EvaluationContext,
    ) -> Result<Output> {
        for name in [&parent, &child] {
            require_writable_with_path(name, context.search_path, "table")?;
            table_with_path(self, name, context.search_path)?;
            if let Some(actor) = context.role_oid {
                self.check_relation_owner(actor, &name.name, "table")?
            }
        }
        let (parent, child) = (parent.name, child.name);
        if self
            .partitions
            .children
            .get(&child)
            .is_none_or(|(p, ..)| *p != parent)
        {
            return Err(SqlError::new(
                "42P01",
                format!(r#"relation "{child}" is not a partition of relation "{parent}""#),
            ));
        }
        if !self.partitions.lists.contains(&parent)
            || self.partitioned(&child)
            || [&parent, &child].iter().any(|name| {
                let t = &self.tables[*name];
                t.index_names().next().is_some()
                    || !t.foreign_keys.is_empty()
                    || !t.checks.is_empty()
                    || !t.triggers.is_empty()
            })
            || self.tables.values().any(|t| {
                t.foreign_keys
                    .iter()
                    .any(|fk| fk.parent == self.relation_oids[&parent])
            })
        {
            return Err(SqlError::new(
                "0A000",
                "DETACH PARTITION requires a simple LIST leaf",
            ));
        }
        let mut staged = self.clone();
        staged.partitions.children.remove(&child);
        staged.partitions.text_bounds.remove(&child);
        staged.partitions.defaults.remove(&child);
        let leaf = staged.tables.get_mut(&child).unwrap();
        leaf.parents.clear();
        leaf.inherited_slots.clear();
        staged.class_catalog.take();
        staged.column_catalogs = Default::default();
        staged.validate()?;
        *self = staged;
        Ok(Output::command("ALTER TABLE"))
    }

    pub(super) fn attach_partition(
        &mut self,
        parent: RelationName,
        child: RelationName,
        bound: crate::sql::parser::PartitionBound,
        context: EvaluationContext,
    ) -> Result<Output> {
        use crate::sql::parser::PartitionBound;
        require_writable_with_path(&parent, context.search_path, "table")?;
        require_writable_with_path(&child, context.search_path, "table")?;
        let root = table_with_path(self, &parent, context.search_path)?;
        let leaf = table_with_path(self, &child, context.search_path)?;
        for name in [&parent.name, &child.name] {
            self.require_ordinary(name)?;
            if !self.tables.contains_key(name) {
                return Err(SqlError::new(
                    "42809",
                    "ATTACH PARTITION requires ordinary tables",
                ));
            }
            if let Some(actor) = context.role_oid {
                self.check_relation_owner(actor, name, "table")?;
            }
        }
        if child.name == parent.name
            || !leaf.parents.is_empty()
            || self.has_children(&child.name) && !self.partitioned(&child.name)
            || self.partitions.roots.contains_key(&child.name)
            || root.index_names().count() != root.unique_indexes.len()
            || !root.unique_indexes.is_empty() && self.partitioned(&child.name)
            || !root.checks.is_empty()
            || self.relation_oids[&child.name] <= self.relation_oids[&parent.name]
        {
            return Err(SqlError::new(
                "0A000",
                "expected a newer standalone table or partition tree and a compatible parent",
            ));
        }
        if leaf.columns.len() != root.columns.len() {
            return Err(SqlError::new("42804", "incompatible partition columns"));
        }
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
        match bound {
            PartitionBound::Hash(bounds) => {
                if !staged.tables[&child.name].inherited_slots.is_empty() {
                    return Err(SqlError::new(
                        "0A000",
                        "hash partitions require matching physical layouts",
                    ));
                }
                staged.add_hash_child(&child.name, &parents, bounds)?;
            }
            PartitionBound::Number(bounds, list) => {
                staged.add_range_child(&child.name, &parents, bounds, list)?
            }
            PartitionBound::Text(values) => {
                staged.add_text_child(&child.name, &parents, &values)?
            }
            PartitionBound::Tuple(bounds) => {
                staged.add_tuple_child(&child.name, &parents, bounds)?
            }
        }
        for name in std::iter::once(child.name.as_str()).chain(staged.descendants(&child.name)) {
            let router = staged.hash_router(&parents[0])?;
            let path = if router.is_some() {
                vec![]
            } else {
                staged.partition_path(name)?
            };
            for row in staged.tables[name].rows.iter() {
                let valid = if let Some(router) = &router {
                    router.child(row)?.is_some_and(|v| v == name)
                } else {
                    staged.matches_path(&path, row)?
                };
                if !valid {
                    return Err(SqlError::new(
                        "23514",
                        format!(
                            r#"partition constraint of relation "{name}" is violated by some row"#
                        ),
                    ));
                }
            }
        }
        staged.inherit_partition_key(&child.name, context)?;
        staged.class_catalog.take();
        staged.column_catalogs = Default::default();
        staged.validate()?;
        *self = staged;
        Ok(Output::command("ALTER TABLE"))
    }
}

impl Catalog {
    pub(super) fn normalize_bound(
        &self,
        name: &str,
        options: &mut crate::sql::parser::CreateOptions,
    ) -> Result<()> {
        let [parent] = options.parents.as_slice() else {
            return Ok(());
        };
        let Some(position) = options.bound_position else {
            return Ok(());
        };
        let root = &parent.name;
        if self.tables.contains_key(root) && !self.partitioned(root) {
            return Err(SqlError::new(
                "42P17",
                format!(r#""{root}" is not partitioned"#),
            ));
        }
        if options.default_bound {
            if self.partitions.roots.contains_key(root) {
                return Err(SqlError::new(
                    "42P16",
                    "a hash-partitioned table may not have a default partition",
                ));
            }
            if let Some(other) = self.default_child(root) {
                return Err(SqlError::new(
                    "42P17",
                    format!(
                        r#"partition "{name}" conflicts with existing default partition "{other}""#
                    ),
                )
                .at(position));
            }
            return Ok(());
        }
        if !self.partitioned(root) {
            return Ok(());
        }
        let list = self.partitions.lists.contains(root);
        let hash = self.partitions.roots.contains_key(root);
        if list != (options.list_bound || options.text_bound.is_some())
            || hash != options.hash_bound.is_some()
        {
            let strategy = if list {
                "list"
            } else if hash {
                "hash"
            } else {
                "range"
            };
            return Err(SqlError::new(
                "42P16",
                format!("invalid bound specification for a {strategy} partition"),
            )
            .at(position));
        }
        if !hash && !list {
            let arity = self.range_keys[root].len();
            let widths = options
                .tuple_bound
                .as_ref()
                .map_or((1, 1), |bound| (bound.lower.len(), bound.upper.len()));
            for (clause, width) in [("FROM", widths.0), ("TO", widths.1)] {
                if width != arity {
                    return Err(SqlError::new(
                        "42P16",
                        format!("{clause} must specify exactly one value per partitioning column"),
                    ));
                }
            }
        }
        if list && let Some(values) = &options.text_bound {
            for (value, &pos) in values.iter().zip(&options.bound_positions) {
                if let Some((other, _)) =
                    self.partitions.text_bounds.iter().find(|(n, existing)| {
                        self.partitions
                            .children
                            .get(*n)
                            .is_some_and(|(p, ..)| p == root)
                            && existing.contains(value)
                    })
                {
                    return Err(SqlError::new(
                        "42P17",
                        format!(r#"partition "{name}" would overlap partition "{other}""#),
                    )
                    .at(pos));
                }
            }
        }
        if !list
            && let Some((lo, hi)) = options.range_bound
            && let [from, to] = options.bound_positions.as_slice()
        {
            if lo >= hi {
                return Err(SqlError::new(
                    "42P17",
                    format!(r#"empty range bound specified for partition "{name}""#),
                )
                .at(*from)
                .detail(format!(
                    "Specified lower bound ({lo}) is greater than or equal to upper bound ({hi})."
                )));
            }
            if !self.tuple_range(root)
                && let Some((other, (_, start, _))) = self
                    .partitions
                    .children
                    .iter()
                    .filter(|(id, (p, start, end))| {
                        p == root
                            && !self.partitions.defaults.contains(*id)
                            && lo < *end
                            && *start < hi
                    })
                    .min_by_key(|(_, (_, start, _))| start)
            {
                return Err(SqlError::new(
                    "42P17",
                    format!(r#"partition "{name}" would overlap partition "{other}""#),
                )
                .at(if lo < *start { *to } else { *from }));
            }
        }
        if list && !self.partitions.row_keys.contains_key(root) {
            let column = &self.tables[root].columns[self.range_key(root)?];
            if options.boolean_bound && column.ty != Type::Bool
                || column.ty == Type::Bool && options.list_bound
            {
                return Err(SqlError::new(
                    "42804",
                    format!(
                        r#"specified value cannot be cast to type {} for column "{}""#,
                        column.ty.display_name(),
                        column.name
                    ),
                )
                .at(options.bound_value_position.unwrap_or(position)));
            }
            if column.ty == Type::Scalar(crate::sql::discovery::Kind::Money)
                && let Some((start, end)) = options.range_bound.take()
            {
                if end.abs_diff(start) > 128 {
                    return Err(limit("too many money list bounds"));
                }
                options.text_bound = Some((start..end).map(|i| Some(i.to_string())).collect());
                options.list_bound = false;
            }
        }
        if !list
            || self.partitions.text_keys.contains_key(root)
            || self.partitions.row_keys.contains_key(root)
        {
            return Ok(());
        }
        let Some(values) = options.text_bound.as_ref() else {
            return Ok(());
        };
        if values.as_slice() == [None] {
            return Ok(());
        }
        let ty = self.tables[root].columns[self.range_key(root)?].ty;
        let mut first = None;
        let mut last = None;
        for raw in values {
            let Some(raw) = raw else {
                return Err(SqlError::new(
                    "0A000",
                    "mixed NULL and integer list bounds are unsupported",
                ));
            };
            let Value::Integer(n) =
                crate::sql::types::cast(Value::Text(raw.clone()), Type::Unknown, ty)?
            else {
                return Err(limit("invalid integer bound"));
            };
            if let Some(prev) = last
                && Some(prev) != n.checked_sub(1)
            {
                return Err(SqlError::new(
                    "0A000",
                    "integer LIST bounds must be consecutive",
                ));
            }
            first.get_or_insert(n);
            last = Some(n);
        }
        if values.len() > 128 {
            return Err(limit("too many integer list bounds"));
        }
        let upper = last
            .and_then(|n| n.checked_add(1))
            .ok_or_else(|| SqlError::new("22003", "list bound exceeds supported range"))?;
        options.text_bound = None;
        options.list_bound = true;
        options.range_bound = Some((first.ok_or_else(|| limit("empty list bound"))?, upper));
        Ok(())
    }
}
