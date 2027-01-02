use super::*;
use crate::sql::{
    parser::{PartitionExpression, PartitionFunction, RangeDatum as Datum, TupleBound},
    regclass::quote,
};

impl TupleBound {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self
                .lower
                .iter()
                .chain(&self.upper)
                .map(|v| {
                    std::mem::size_of::<Datum>() + if let Datum::Text(s) = v { s.len() } else { 0 }
                })
                .sum::<usize>()
    }

    pub(super) fn definition(&self) -> String {
        let endpoint = |values: &[Datum]| {
            values
                .iter()
                .map(|v| match v {
                    Datum::Integer(i) if *i < 0 => format!("'{i}'"),
                    Datum::Integer(i) => i.to_string(),
                    Datum::Text(s) => format!("'{}'", s.replace('\'', "''")),
                    Datum::Min => "MINVALUE".into(),
                    Datum::Max => "MAXVALUE".into(),
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "FOR VALUES FROM ({}) TO ({})",
            endpoint(&self.lower),
            endpoint(&self.upper)
        )
    }

    fn contains(&self, key: &[Datum], parent: &str, parts: &hash_partition::Partitions) -> bool {
        parts.compare(parent, &self.lower, key).is_le()
            && parts.compare(parent, key, &self.upper).is_lt()
    }
}

impl PartitionExpression {
    pub(super) fn evaluate(self, value: i64) -> Result<i64> {
        i32::try_from(value)
            .ok()
            .and_then(|n| match self {
                Self::Offset(delta)
                | Self::Function(PartitionFunction::SqlOffset { delta, .. }) => {
                    n.checked_add(delta)
                }
                Self::Function(PartitionFunction::Abs) => n.checked_abs(),
                Self::Function(PartitionFunction::Substr { .. }) => None,
            })
            .map(i64::from)
            .ok_or_else(|| SqlError::new("22003", "integer out of range"))
    }
    pub(super) fn sql(self, key: &str, definition: bool, catalog: &Catalog) -> String {
        let key = quote(key);
        match self {
            Self::Offset(delta) => {
                let n = partition_constraint::integer(i64::from(delta), Type::Int4);
                let expr = format!("({key} + {n})");
                if definition {
                    format!("({expr})")
                } else {
                    expr
                }
            }
            Self::Function(PartitionFunction::SqlOffset { oid, .. }) => {
                format!("{}({key})", quote(&catalog.routines.definitions[&oid].name))
            }
            Self::Function(PartitionFunction::Abs) => format!("abs({key})"),
            Self::Function(PartitionFunction::Substr { start, length }) => {
                format!("substr({key}, {start}, {length})")
            }
        }
    }
}

pub(super) struct TupleKey {
    columns: Vec<(usize, Type, Option<PartitionExpression>)>,
}

impl TupleKey {
    fn check(&self, values: &[Datum], clause: &str) -> Result<()> {
        if values.len() != self.columns.len() {
            return Err(SqlError::new(
                "42P16",
                format!("{clause} must specify exactly one value per partitioning column"),
            ));
        }
        let mut infinite = None;
        for (v, (_, ty, _)) in values.iter().zip(&self.columns) {
            if let Some(previous) = infinite.filter(|previous| *previous != v) {
                let kind = if previous == &Datum::Min {
                    "MINVALUE"
                } else {
                    "MAXVALUE"
                };
                return Err(SqlError::new(
                    "42804",
                    format!("every bound following {kind} must also be {kind}"),
                ));
            }
            match (ty, v) {
                (_, Datum::Min | Datum::Max) => infinite = Some(v),
                (Type::Text, Datum::Text(s)) if !s.contains('\0') => (),
                (Type::Int4, Datum::Integer(n)) if i32::try_from(*n).is_ok() => (),
                (Type::Int2, Datum::Integer(n)) if i16::try_from(*n).is_ok() => (),
                (Type::Int8, Datum::Integer(_)) => (),
                _ => {
                    return Err(SqlError::new(
                        "42804",
                        "range bound does not match partition key type",
                    ));
                }
            }
        }
        Ok(())
    }

    pub(super) fn evaluate(&self, row: &[Value]) -> Result<Vec<Value>> {
        self.columns
            .iter()
            .map(|(i, ty, offset)| match (row.get(*i), ty) {
                (Some(Value::Null), _) => Ok(Value::Null),
                (Some(v @ Value::Text(text)), Type::Text) => {
                    if let Some(PartitionExpression::Function(PartitionFunction::Substr {
                        start,
                        length,
                    })) = offset
                    {
                        let skip = (*start - 1).max(0) as usize;
                        let take = (*length - i32::from(*start == 0)).max(0) as usize;
                        Ok(Value::Text(text.chars().skip(skip).take(take).collect()))
                    } else {
                        Ok(v.clone())
                    }
                }
                (Some(Value::Integer(n)), Type::Int2 | Type::Int4 | Type::Int8) => {
                    if let Some(offset) = offset {
                        Ok(Value::Integer(offset.evaluate(*n)?))
                    } else {
                        Ok(Value::Integer(*n))
                    }
                }
                _ => Err(limit("invalid range partition row")),
            })
            .collect()
    }

    // A NULL in any position excludes the row from all non-default ranges.
    fn tuple(values: &[Value]) -> Option<Vec<Datum>> {
        values
            .iter()
            .map(|v| match v {
                Value::Integer(n) => Some(Datum::Integer(*n)),
                Value::Text(s) => Some(Datum::Text(s.clone())),
                _ => None,
            })
            .collect()
    }
}

impl Catalog {
    pub(super) fn tuple_range(&self, parent: &str) -> bool {
        // Text and expression keys retain typed bounds, even for a single key.
        self.range_keys.get(parent).is_some_and(|keys| {
            keys.len() > 1 || self.partitions.orders.contains_key(parent) || self.partitions.range_offsets.contains_key(parent) ||
            matches!(keys.as_slice(),[key] if self.tables.get(parent).is_some_and(|t| t.columns.iter().any(|c| c.name==*key && matches!(c.ty,Type::Text|Type::Collated(crate::sql::collation::Locale::C)))))
        }) && !self.partitions.roots.contains_key(parent)
            && !self.partitions.lists.contains(parent)
    }

    pub(super) fn tuple_key(&self, parent: &str) -> Result<TupleKey> {
        self.tuple_key_for(parent, parent)
    }

    pub(super) fn tuple_key_for(&self, parent: &str, relation: &str) -> Result<TupleKey> {
        let invalid = || SqlError::new("0A000", "unsupported typed range partition key");
        if !self.tuple_range(parent) {
            return Err(invalid());
        }
        let root = self.tables.get(relation).ok_or_else(invalid)?;
        let keys = &self.range_keys[parent];
        let offsets = self.partitions.range_offsets.get(parent);
        if offsets.is_some_and(|m| m.is_empty() || m.keys().any(|i| *i >= keys.len())) {
            return Err(invalid());
        }
        let columns = keys
            .iter()
            .enumerate()
            .map(|(i, key)| {
                let (slot, col) = root
                    .columns
                    .iter()
                    .enumerate()
                    .find(|(_, c)| c.name == *key)
                    .ok_or_else(invalid)?;
                let offset = offsets.and_then(|m| m.get(&i)).copied();
                let ty = match col.ty.domain_base() {
                    Type::Collated(crate::sql::collation::Locale::C) => Type::Text,
                    ty => ty,
                };
                if !matches!(ty, Type::Text | Type::Int2 | Type::Int4 | Type::Int8)
                    || match offset {
                        Some(PartitionExpression::Function(PartitionFunction::Substr {
                            start,
                            length,
                        })) => col.ty != Type::Text || start < 0 || length < 0,
                        Some(_) => ty != Type::Int4,
                        None => false,
                    }
                {
                    return Err(invalid());
                }
                Ok((slot, ty, offset))
            })
            .collect::<Result<_>>()?;
        Ok(TupleKey { columns })
    }

    pub(super) fn partition_key_sql(
        &self,
        parent: &str,
        keys: &[String],
        definition: bool,
    ) -> String {
        let offsets = self.partitions.range_offsets.get(parent);
        if let Some(whole) = self.partitions.row_keys.get(parent) {
            return partition_row::expression(parent, None, *whole, keys.iter().map(|k| quote(k)));
        }
        if let [name] = keys {
            let key = quote(name);
            if self.partitions.text_keys.get(parent) == Some(&true) {
                return format!("lower({key})");
            }
            if let Some(divisor) = self.partitions.divisors.get(parent) {
                let expr = format!("({key} % {divisor})");
                return if definition {
                    format!("({expr})")
                } else {
                    expr
                };
            }
        }
        keys.iter()
            .enumerate()
            .map(|(i, name)| {
                let mut key = offsets
                    .and_then(|m| m.get(&i))
                    .map_or_else(|| quote(name), |expr| expr.sql(name, definition, self));
                if definition && let Some(order) = self.partitions.order(parent, i) {
                    key.push_str(order.suffix());
                }
                key
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub(super) fn missing_partition(
        &self,
        parent: &str,
        values: &[Value],
        actor: Option<u32>,
    ) -> SqlError {
        let error = SqlError::new(
            "23514",
            format!(r#"no partition of relation "{parent}" found for row"#),
        );
        if !self.partition_key_visible(parent, actor) {
            return error;
        }
        let keys = self.partition_key_sql(parent, &self.range_keys[parent], false);
        let values = checks::row_values(values);
        error.detail(format!(
            "Partition key of the failing row contains ({keys}) = ({values})."
        ))
    }

    fn tuple_bounds<'a>(
        &'a self,
        parent: &str,
    ) -> impl Iterator<Item = (&'a String, &'a TupleBound)> {
        self.partitions
            .tuple_bounds
            .iter()
            .filter(move |(child, _)| {
                self.partitions
                    .children
                    .get(*child)
                    .is_some_and(|(p, ..)| p == parent)
            })
    }

    pub(super) fn tuple_child(&self, parent: &str, values: &[Value]) -> Option<&String> {
        if let Some(tuple) = TupleKey::tuple(values) {
            if let Some((child, _)) = self
                .tuple_bounds(parent)
                .find(|(_, bound)| bound.contains(&tuple, parent, &self.partitions))
            {
                return Some(child);
            }
        }
        self.default_child(parent)
    }

    fn check_tuple_bound(
        &self,
        parent: &str,
        name: &str,
        bound: &TupleBound,
        key: &TupleKey,
        positions: &[usize],
    ) -> Result<()> {
        key.check(&bound.lower, "FROM")?;
        key.check(&bound.upper, "TO")?;
        if self
            .partitions
            .compare(parent, &bound.lower, &bound.upper)
            .is_ge()
        {
            return Err(SqlError::new(
                "42P17",
                "empty range bound specified for partition",
            ));
        }
        if let Some((other, b)) = self
            .tuple_bounds(parent)
            .filter(|(other, b)| {
                *other != name
                    && self
                        .partitions
                        .compare(parent, &b.lower, &bound.upper)
                        .is_lt()
                    && self
                        .partitions
                        .compare(parent, &bound.lower, &b.upper)
                        .is_lt()
            })
            .min_by(|(_, a), (_, b)| self.partitions.compare(parent, &a.lower, &b.lower))
        {
            let error = SqlError::new(
                "42P17",
                format!(r#"partition "{name}" would overlap partition "{other}""#),
            );
            let index = if self
                .partitions
                .compare(parent, &bound.lower, &b.lower)
                .is_lt()
            {
                bound.lower.len()
                    + bound
                        .upper
                        .iter()
                        .zip(&b.lower)
                        .position(|(x, y)| x != y)
                        .unwrap_or(0)
            } else {
                // Adjacent partitions share a boundary, represented by the exclusive upper end.
                bound
                    .lower
                    .iter()
                    .zip(&b.lower)
                    .position(|(x, y)| x != y)
                    .unwrap_or_else(|| {
                        if self
                            .tuple_bounds(parent)
                            .any(|(_, other)| other.upper == b.lower)
                        {
                            b.lower.len() - 1
                        } else {
                            0
                        }
                    })
            };
            return Err(match positions.get(index) {
                Some(pos) => error.at(*pos),
                None => error,
            });
        }
        Ok(())
    }

    pub(super) fn add_tuple_child(
        &mut self,
        name: &str,
        parents: &[String],
        bound: TupleBound,
    ) -> Result<()> {
        self.add_tuple_child_at(name, parents, bound, &[])
    }

    pub(super) fn add_tuple_child_at(
        &mut self,
        name: &str,
        parents: &[String],
        bound: TupleBound,
        positions: &[usize],
    ) -> Result<()> {
        let [parent] = parents else {
            return Err(limit("missing partition parent"));
        };
        let key = self.tuple_key(parent)?;
        self.check_tuple_bound(parent, name, &bound, &key, positions)?;
        if let Some(default) = self.default_child(parent) {
            for name in std::iter::once(default.as_str()).chain(self.descendants(default)) {
                let layout = self.tuple_key_for(parent, name)?;
                for row in self.tables[name].rows.iter() {
                    if TupleKey::tuple(&layout.evaluate(row)?)
                        .is_some_and(|t| bound.contains(&t, parent, &self.partitions))
                    {
                        return Err(SqlError::new(
                            "23514",
                            format!(
                                r#"updated partition constraint for default partition "{default}" would be violated by some row"#
                            ),
                        ));
                    }
                }
            }
        }
        self.partitions.tuple_bounds.insert(name.into(), bound);
        self.partitions
            .children
            .insert(name.into(), (parent.clone(), 0, 0));
        Ok(())
    }

    pub(super) fn validate_tuple_metadata(&self) -> Result<()> {
        for (parent, orders) in &self.partitions.orders {
            let key = self.tuple_key(parent)?;
            if orders.is_empty()
                || orders.iter().any(|(i, order)| {
                    !key.columns
                        .get(*i)
                        .is_some_and(|(_, ty, _)| order.valid(*ty))
                })
            {
                return Err(limit("invalid range key ordering"));
            }
        }
        for (parent, expressions) in &self.partitions.range_offsets {
            if self.partitions.lists.contains(parent) {
                let slot = self.range_key(parent)?;
                if expressions.len() != 1
                    || !expressions.contains_key(&0)
                    || matches!(
                        expressions.get(&0),
                        Some(PartitionExpression::Function(
                            PartitionFunction::Substr { .. }
                        ))
                    )
                    || self.partitions.divisors.contains_key(parent)
                    || self.tables[parent].columns[slot].ty != Type::Int4
                {
                    return Err(SqlError::new("0A000", "invalid integer LIST expression"));
                }
            } else {
                self.tuple_key(parent)?;
            }
        }
        for name in self.partitions.tuple_bounds.keys() {
            if self.partitions.defaults.contains(name)
                || !matches!(self.partitions.children.get(name),Some((parent,0,0)) if self.tuple_range(parent))
            {
                return Err(limit("invalid tuple partition bound"));
            }
        }
        Ok(())
    }

    pub(super) fn validate_tuple_child(&self, name: &str, parent: &str) -> Result<()> {
        let key = self.tuple_key(parent)?;
        let invalid = || limit("invalid typed range partition");
        if self.partitions.defaults.contains(name) {
            if self.default_child(parent).is_none_or(|n| n != name) {
                return Err(invalid());
            }
        } else {
            self.check_tuple_bound(
                parent,
                name,
                self.partitions.tuple_bounds.get(name).ok_or_else(invalid)?,
                &key,
                &[],
            )?;
        }
        Ok(())
    }
}

impl Catalog {
    pub(super) fn partition_function_user(&self, oid: u32) -> Option<&str> {
        self.partitions.range_offsets.iter().find_map(|(name,map)|map.values().any(|expr|matches!(expr,PartitionExpression::Function(PartitionFunction::SqlOffset{oid:id,..}) if *id==oid)).then_some(name.as_str()))
    }

    pub(super) fn validate_partition_functions(&self) -> Result<()> {
        for expr in self
            .partitions
            .range_offsets
            .values()
            .flat_map(|m| m.values())
        {
            if let PartitionExpression::Function(PartitionFunction::SqlOffset { oid, delta }) = expr
                && self.routines.partition_offset(*oid) != Some(*delta)
            {
                return Err(SqlError::new(
                    "0A000",
                    "partition function no longer matches the stored expression",
                ));
            }
        }
        Ok(())
    }
}
