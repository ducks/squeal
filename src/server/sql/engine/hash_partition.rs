use super::*;

type Key = (Type, Option<u32>);
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Partitions {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) row_keys: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) orders: BTreeMap<String, BTreeMap<usize, partition_order::Order>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) range_offsets:
        BTreeMap<String, BTreeMap<usize, crate::sql::parser::PartitionExpression>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) tuple_bounds: BTreeMap<String, crate::sql::parser::TupleBound>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) indexes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(super) defaults: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(super) lists: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) divisors: BTreeMap<String, i32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    // true applies lower(text) using the database C locale, false uses the raw column.
    pub(super) text_keys: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    // Store declaration order for pg_get_expr and constraint deparsing. Old
    // snapshots serialized their sorted set as the same JSON array.
    pub(super) text_bounds: BTreeMap<String, Vec<Option<String>>>,
    pub(super) roots: BTreeMap<String, Vec<Key>>,
    pub(super) children: BTreeMap<String, (String, i64, i64)>,
}

impl Partitions {
    pub(super) fn empty(&self) -> bool {
        self.indexes.is_empty()
            && self.row_keys.is_empty()
            && self.orders.is_empty()
            && self.range_offsets.is_empty()
            && self.tuple_bounds.is_empty()
            && self.lists.is_empty()
            && self.divisors.is_empty()
            && self.text_keys.is_empty()
            && self.text_bounds.is_empty()
            && self.defaults.is_empty()
            && self.roots.is_empty()
            && self.children.is_empty()
    }
}
fn invalid(message: impl Into<String>) -> SqlError {
    SqlError::new("22023", message.into())
}

fn bounds(m: i64, r: i64) -> Result<()> {
    if m <= 0 || m > i32::MAX as i64 {
        return Err(invalid(
            "modulus for hash partition must be an integer value greater than zero",
        ));
    }
    if r < 0 {
        return Err(invalid(
            "remainder for hash partition must be an integer value greater than or equal to zero",
        ));
    }
    if r >= m {
        return Err(invalid(
            "remainder for hash partition must be less than modulus",
        ));
    }
    Ok(())
}

impl Catalog {
    pub(super) fn hash_keys(&self) -> BTreeMap<u32, Vec<Key>> {
        self.partitions
            .roots
            .iter()
            .filter_map(|(n, k)| Some((*self.relation_oids.get(n)?, k.clone())))
            .collect()
    }
    pub(super) fn add_hash_keys(
        &mut self,
        name: &str,
        columns: &[Column],
        names: &[String],
        ops: Vec<Option<String>>,
    ) -> Result<()> {
        let mut keys = Vec::new();
        for (n, op) in names.iter().zip(ops) {
            let ty = columns
                .iter()
                .find(|c| &c.name == n)
                .ok_or_else(|| invalid("unknown partition key"))?
                .ty;
            let function = match op {
                Some(op) => Some(self.hash_support(&op, ty).ok_or_else(|| {
                    SqlError::new("42704", "missing extended hash support procedure")
                })?),
                None if matches!(ty, Type::Text | Type::Varchar(_) | Type::Int4) => None,
                None => {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported default hash operator class",
                    ));
                }
            };
            keys.push((ty, function));
        }
        self.partitions.roots.insert(name.into(), keys);
        Ok(())
    }
    pub(super) fn add_hash_child(
        &mut self,
        name: &str,
        parents: &[String],
        (m, r): (i64, i64),
    ) -> Result<()> {
        bounds(m, r)?;
        let [parent] = parents else {
            return Err(invalid("missing partition parent"));
        };
        if !self.partitions.roots.contains_key(parent) {
            return Err(SqlError::new("42P17", "parent is not partitioned by hash"));
        }
        self.check_hash_depth(name, parent)?;
        if self.partitioned(name) && !self.partitions.roots.contains_key(name) {
            return Err(SqlError::new(
                "0A000",
                "mixed hash partition trees are unsupported",
            ));
        }
        let mut siblings = self
            .partitions
            .children
            .iter()
            .filter_map(|(id, (p, modulus, rem))| (p == parent).then_some((*modulus, *rem, id)))
            .collect::<Vec<_>>();
        siblings.sort_unstable();
        let bad = || {
            SqlError::new(
                "42P17",
                "every hash partition modulus must be a factor of the next larger modulus",
            )
        };
        let split = siblings.partition_point(|(modulus, _, _)| *modulus <= m);
        if let Some((prev, _, other)) = siblings[..split].last()
            && m % prev != 0
        {
            return Err(bad().detail(format!(r#"The new modulus {m} is not divisible by {prev}, the modulus of existing partition "{other}"."#)));
        }
        if let Some((next, _, other)) = siblings.get(split)
            && next % m != 0
        {
            return Err(bad().detail(format!(r#"The new modulus {m} is not a factor of {next}, the modulus of existing partition "{other}"."#)));
        }
        for (other_m, other_r, other) in siblings {
            let common = m.min(other_m);
            if other_r % common == r % common {
                return Err(SqlError::new(
                    "42P17",
                    format!(r#"partition "{name}" would overlap partition "{other}""#),
                ));
            }
        }
        self.partitions
            .children
            .insert(name.into(), (parent.clone(), m, r));
        Ok(())
    }
    pub(super) fn validate_hash_partitions(&self) -> Result<()> {
        self.validate_tuple_metadata()?;
        for parent in self.partitions.row_keys.keys() {
            self.row_slots(parent, parent)?;
        }
        for n in &self.partitions.defaults {
            if !matches!(self.partitions.children.get(n), Some((p,0,0)) if !self.partitions.roots.contains_key(p))
            {
                return Err(limit("invalid default partition"));
            }
        }
        for name in self.partitions.text_keys.keys() {
            if !self.partitions.lists.contains(name) || self.partitions.divisors.contains_key(name)
            {
                return Err(limit("invalid text list partition"));
            }
            self.range_key(name)?;
        }
        for child in self.partitions.text_bounds.keys() {
            if self.partitions.defaults.contains(child)
                || !matches!(self.partitions.children.get(child),Some((p,0,0)) if self.partitions.lists.contains(p))
            {
                return Err(limit("invalid text bound"));
            }
        }
        for (n, d) in &self.partitions.divisors {
            if *d <= 0 || !self.partitions.lists.contains(n) {
                return Err(limit("invalid partition divisor"));
            }
        }
        for n in &self.partitions.lists {
            if self.partitions.roots.contains_key(n)
                || !self.partitions.row_keys.contains_key(n)
                    && self.range_keys.get(n).is_none_or(|k| k.len() != 1)
            {
                return Err(limit("invalid list partition key"));
            }
        }
        for (n, keys) in &self.partitions.roots {
            let names = self
                .range_keys
                .get(n)
                .ok_or_else(|| invalid("missing hash keys"))?;
            let t = self
                .tables
                .get(n)
                .ok_or_else(|| invalid("missing hash root"))?;
            if names.len() != keys.len()
                || names.iter().zip(keys).any(|(name, (ty, f))| {
                    !t.columns.iter().any(|c| c.name == *name && c.ty == *ty)
                        || match f {
                            Some(oid) => !self.has_hash_support(*oid, *ty),
                            None => !matches!(ty, Type::Int4 | Type::Text | Type::Varchar(_)),
                        }
                })
            {
                return Err(invalid("invalid partition hash support"));
            }
        }
        let mut classes = BTreeMap::<_, BTreeMap<i64, BTreeSet<i64>>>::new();
        for (n, (parent, m, r)) in &self.partitions.children {
            if !self.partitions.roots.contains_key(parent) {
                self.validate_range_child(n, parent, *m, *r)?;
                continue;
            }
            bounds(*m, *r)?;
            self.check_hash_depth(n, parent)?;
            let root = &self.tables[parent];
            let leaf = self
                .tables
                .get(n)
                .ok_or_else(|| invalid("missing hash partition"))?;
            if !classes
                .entry(parent)
                .or_default()
                .entry(*m)
                .or_default()
                .insert(*r)
                || self.partitioned(n) && !self.partitions.roots.contains_key(n)
                || leaf.parents.as_slice() != std::slice::from_ref(parent)
                || !leaf.inherited_slots.is_empty()
                || leaf.columns.len() != root.columns.len()
                || leaf
                    .columns
                    .iter()
                    .zip(&root.columns)
                    .any(|(a, b)| a.name != b.name || a.ty != b.ty)
            {
                return Err(invalid("invalid hash partition"));
            }
        }
        for groups in classes.values() {
            let mut previous = 1;
            for (&m, remainders) in groups {
                if m % previous != 0
                    || groups.range(..m).any(|(&smaller, seen)| {
                        remainders.iter().any(|r| seen.contains(&(r % smaller)))
                    })
                {
                    return Err(invalid("invalid hash partition bounds"));
                }
                previous = m;
            }
        }
        Ok(())
    }

    pub(super) fn hash_router(&self, parent: &str) -> Result<Option<HashRouter<'_>>> {
        let Some(keys) = self.partitions.roots.get(parent) else {
            return Ok(None);
        };
        if keys
            .iter()
            .any(|(_, f)| f.is_some_and(|oid| !self.routines.partition_hash_safe(oid)))
        {
            return Err(SqlError::new(
                "0A000",
                "hash routing requires an immutable scalar hash function",
            ));
        }
        let columns = &self.tables[parent].columns;
        let slots = self.range_keys[parent]
            .iter()
            .map(|key| {
                columns
                    .iter()
                    .position(|c| c.name == *key)
                    .ok_or_else(|| invalid("missing hash partition key"))
            })
            .collect::<Result<_>>()?;
        let mut children = BTreeMap::<u64, BTreeMap<u64, &String>>::new();
        for (name, (p, m, r)) in &self.partitions.children {
            if p == parent {
                children
                    .entry(*m as u64)
                    .or_default()
                    .insert(*r as u64, name);
            }
        }
        Ok(Some(HashRouter {
            keys,
            slots,
            children,
            routines: &self.routines,
        }))
    }

    // SQL support procedures are compiled by validate_local before any
    // stored rows can be checked against their hash partition.
    fn check_hash_depth<'a>(&'a self, name: &str, mut parent: &'a str) -> Result<()> {
        let mut levels = 1 + usize::from(self.partitioned(name));
        while let Some((next, ..)) = self.partitions.children.get(parent) {
            levels += 1;
            if levels > super::range_partition::MAX_LEVELS {
                return Err(limit("partition nesting limit exceeded"));
            }
            if !self.partitions.roots.contains_key(next) {
                return Err(invalid("non-hash ancestor"));
            }
            parent = next;
        }
        Ok(())
    }
    pub(super) fn matches_hash_path(&self, name: &str, row: &[Value]) -> Result<bool> {
        let mut child = name;
        while let Some((parent, ..)) = self.partitions.children.get(child) {
            let router = self
                .hash_router(parent)?
                .ok_or_else(|| invalid("missing hash ancestor"))?;
            if router.child(row)?.is_none_or(|n| n != child) {
                return Ok(false);
            }
            child = parent;
        }
        Ok(true)
    }
    pub(super) fn validate_hash_rows(&self) -> Result<()> {
        for parent in self.partitions.roots.keys() {
            if !self.partitions.children.iter().any(|(child, (p, ..))| {
                p == parent && (self.partitioned(child) || !self.tables[child].rows.is_empty())
            }) {
                continue;
            }
            let router = self.hash_router(parent)?.expect("registered hash root");
            for name in router.children.values().flat_map(|g| g.values()) {
                for row in self.partition_rows(name) {
                    if router.child(row)? != Some(*name) {
                        return Err(invalid("row violates hash partition constraint"));
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) struct HashRouter<'a> {
    keys: &'a [Key],
    slots: Vec<usize>,
    children: BTreeMap<u64, BTreeMap<u64, &'a String>>,
    routines: &'a crate::sql::routines::Registry,
}

impl<'a> HashRouter<'a> {
    pub(super) fn values(&self, row: &[Value]) -> Vec<Value> {
        self.slots.iter().map(|&slot| row[slot].clone()).collect()
    }

    pub(super) fn child(&self, row: &[Value]) -> Result<Option<&'a String>> {
        let ctx = EvaluationContext {
            routines: Some(self.routines),
            ..Default::default()
        }
        .maintenance();
        let hash = row_hash(self.keys, &self.values(row), ctx)?;
        Ok(self
            .children
            .iter()
            .find_map(|(modulus, remainders)| remainders.get(&(hash % modulus)).copied()))
    }
}

const SEED: u64 = 0x7a5b22367996dcfd;

// PostgreSQL common/hashfn.c, seeded lookup3 on little-endian machines.
fn extended(bytes: &[u8]) -> u64 {
    lookup(bytes, SEED)
}
pub(in crate::sql) fn lookup(bytes: &[u8], seed: u64) -> u64 {
    fn mix(v: &mut [u32; 3]) {
        for (i, shift) in [4, 6, 8, 16, 19, 4].into_iter().enumerate() {
            let (a, b, c) = (i % 3, (i + 1) % 3, (i + 2) % 3);
            v[a] = v[a].wrapping_sub(v[c]) ^ v[c].rotate_left(shift);
            v[c] = v[c].wrapping_add(v[b]);
        }
    }
    let mut v = [0x9e3779b9u32
        .wrapping_add(bytes.len() as u32)
        .wrapping_add(3923095); 3];
    if seed != 0 {
        v[0] = v[0].wrapping_add((seed >> 32) as u32);
        v[1] = v[1].wrapping_add(seed as u32);
        mix(&mut v);
    }
    let mut chunks = bytes.chunks_exact(12);
    for chunk in &mut chunks {
        for (slot, word) in v.iter_mut().zip(chunk.chunks_exact(4)) {
            *slot = slot.wrapping_add(u32::from_le_bytes(word.try_into().expect("four bytes")));
        }
        mix(&mut v);
    }
    for (i, &byte) in chunks.remainder().iter().enumerate() {
        let shift = (i % 4 + usize::from(i >= 8)) * 8;
        v[i / 4] = v[i / 4].wrapping_add((byte as u32) << shift);
    }
    for (i, shift) in [14, 11, 25, 16, 4, 14, 24].into_iter().enumerate() {
        let (a, b) = ((i + 2) % 3, (i + 1) % 3);
        v[a] = (v[a] ^ v[b]).wrapping_sub(v[b].rotate_left(shift));
    }
    (v[1] as u64) << 32 | v[2] as u64
}

pub(in crate::sql) fn satisfies(
    args: &[Bound],
    values: &[Value],
    variadic: bool,
    ctx: EvaluationContext,
) -> Result<Value> {
    if values[..3].contains(&Value::Null) {
        return Ok(Value::Bool(false));
    }
    let (Value::Integer(m), Value::Integer(r)) = (&values[1], &values[2]) else {
        return Err(invalid("invalid bounds"));
    };
    bounds(*m, *r)?;
    let id = match values[0] {
        Value::Integer(n) => n as u32,
        Value::Relation(oid) => oid,
        _ => return Err(invalid("invalid partition relation")),
    };
    let rels = ctx
        .relations
        .ok_or_else(|| invalid("missing relation context"))?;
    let keys = rels.hash_keys.get(&id).ok_or_else(|| {
        match rels.names.iter().find(|(_, oid)| **oid == id) {
            Some((name, _)) => invalid(format!("\"{name}\" is not a hash partitioned table")),
            None => SqlError::new("XX000", format!("could not open relation with OID {id}")),
        }
    })?;
    let (items, array_type) = if variadic {
        match &values[3] {
            Value::Null => return Ok(Value::Bool(false)),
            Value::Array(a) => (a.values.as_slice(), Some(a.element.ty())),
            _ => return Err(invalid("expected variadic array")),
        }
    } else {
        (&values[3..], None)
    };
    if keys.len() != items.len() {
        return Err(invalid(format!(
            "number of partitioning columns ({}) does not match number of partition keys provided ({})",
            keys.len(),
            items.len()
        )));
    }
    for (i, &(ty, _)) in keys.iter().enumerate() {
        let actual = array_type.unwrap_or_else(|| args[i + 3].ty);
        if actual != ty {
            let q = if variadic { "\"" } else { "" };
            return Err(invalid(format!(
                "column {} of the partition key has type {q}{}{q}, but supplied value is of type {q}{}{q}",
                i + 1,
                ty.display_name(),
                actual.display_name()
            )));
        }
    }
    let hash = row_hash(keys, items, ctx)?;
    Ok(Value::Bool(hash % (*m as u64) == *r as u64))
}

fn row_hash(keys: &[Key], items: &[Value], ctx: EvaluationContext) -> Result<u64> {
    let mut hash = 0u64;
    for (&(ty, function), value) in keys.iter().zip(items) {
        if value == &Value::Null {
            continue;
        }
        let h = if let Some(oid) = function {
            let call = crate::sql::routines::Call::hash(oid, ty);
            let Value::Integer(h) =
                call.invoke(&[value.clone(), Value::Integer(SEED as i64)], ctx)?
            else {
                return Err(invalid("hash support returned null"));
            };
            h as u64
        } else {
            match value {
                Value::Text(text) => extended(text.as_bytes()),
                Value::Integer(n) => extended(&(*n as i32).to_le_bytes()),
                _ => return Err(invalid("unsupported partition key type")),
            }
        };
        hash ^= h
            .wrapping_add(0x49a0f4dd15e5a8e3)
            .wrapping_add(hash << 54)
            .wrapping_add(hash >> 7);
    }
    Ok(hash)
}
