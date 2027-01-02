use super::*;
use std::sync::LazyLock;

pub(super) static CLASS: LazyLock<RelationName> =
    LazyLock::new(|| RelationName::new(Some("pg_catalog".into()), "pg_class".into()));
pub(super) static INHERITS: LazyLock<RelationName> =
    LazyLock::new(|| RelationName::new(Some("pg_catalog".into()), "pg_inherits".into()));

pub(super) fn plan<'a>(
    name: String,
    args: Vec<Expr>,
    catalog: &'a Catalog,
    context: BindingContext,
) -> Result<SourcePlan<'a>> {
    let invalid = || SqlError::new("42883", format!("{name} requires one regclass argument"));
    let [arg] = args.as_slice() else {
        return Err(invalid());
    };
    let value = bind::bind_with_context(arg, &[], context)?;
    if !matches!(
        value.ty,
        Type::Unknown | Type::Regclass | Type::Oid | Type::Int4 | Type::Int2 | Type::Int8
    ) {
        return Err(invalid());
    }
    let tree = name == "pg_partition_tree";
    let col = |field: &str, ty| Column {
        qualifier: Some(name.clone()),
        name: field.into(),
        ty,
    };
    let mut columns = vec![col("relid", Type::Regclass)];
    if tree {
        columns.extend([
            col("parentrelid", Type::Regclass),
            col("isleaf", Type::Bool),
            col("level", Type::Int4),
        ]);
    }
    Ok(SourcePlan {
        columns,
        kind: SourceKind::PartitionLookup(
            Box::new(bind::coerce(value, Type::Regclass)?),
            table(catalog, &CLASS)?,
            table(catalog, &INHERITS)?,
            tree,
        ),
    })
}

pub(super) fn rows(
    value: Value,
    classes: &Table,
    parents: &Table,
    tree: bool,
) -> Result<Vec<Vec<Value>>> {
    let Value::Relation(mut oid) = value else {
        if value == Value::Null {
            return Ok(vec![]);
        }
        return Err(limit("invalid partition relation"));
    };
    let column = |name: &str| {
        classes
            .columns
            .iter()
            .position(|c| c.name == name)
            .ok_or_else(|| limit("missing partition metadata"))
    };
    let kind = column("relkind")?;
    let partition = column("relispartition")?;
    if tree {
        let mut links = BTreeMap::new();
        let mut children: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        for row in parents.rows.iter() {
            if let (Value::Integer(id), Value::Integer(parent)) = (&row[0], &row[1]) {
                links.insert(*id as u32, *parent as u32);
                children
                    .entry(*parent as u32)
                    .or_default()
                    .insert(*id as u32);
            }
        }
        let nodes = classes
            .rows
            .iter()
            .filter_map(|r| {
                let Value::Integer(id) = r[0] else {
                    return None;
                };
                let root = matches!(r[kind], Value::Byte(b'p' | b'I'));
                (root || r[partition] == Value::Bool(true)).then_some((id as u32, root))
            })
            .collect::<BTreeMap<_, _>>();
        let mut queue = std::collections::VecDeque::from([(oid, 0)]);
        let mut rows = Vec::new();
        while let Some((id, level)) = queue.pop_front() {
            let Some(&branch) = nodes.get(&id) else {
                continue;
            };
            if rows.len() >= nodes.len() {
                return Err(limit("cycle in partition tree"));
            }
            rows.push(vec![
                Value::Relation(id),
                links.get(&id).copied().map_or(Value::Null, Value::Relation),
                Value::Bool(!branch),
                Value::Integer(level),
            ]);
            if let Some(ids) = children.get(&id) {
                queue.extend(ids.iter().map(|id| (*id, level + 1)))
            }
        }
        return Ok(rows);
    }
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    loop {
        if !seen.insert(oid) {
            return Err(limit("cycle in partition ancestry"));
        }
        let key = Value::Integer(oid.into());
        let Some(row) = classes.rows.iter().find(|r| r[0] == key) else {
            break;
        };
        let child = row[partition] == Value::Bool(true);
        // Ordinary inheritance also populates pg_inherits, but never forms a partition tree.
        if !child && !matches!(row[kind], Value::Byte(b'p' | b'I')) {
            break;
        }
        result.push(vec![Value::Relation(oid)]);
        if !child {
            break;
        }
        let Some(parent) = parents.rows.iter().find(|r| r[0] == key) else {
            break;
        };
        let Value::Integer(id) = parent[1] else {
            return Err(limit("invalid partition parent"));
        };
        oid = id as u32;
    }
    Ok(result)
}

#[derive(PartialEq)]
enum IndexKey<'a> {
    Unique(&'a [usize]),
    Primary(&'a [usize], &'a [usize], bool),
    Ordinary(&'a [usize], Option<&'a [crate::sql::parser::IndexOrder]>),
}
impl Catalog {
    pub(super) fn partition_roots(&self) -> BTreeMap<u32, u32> {
        let mut roots = BTreeMap::new();
        for name in self
            .range_keys
            .keys()
            .chain(self.partitions.children.keys())
        {
            let mut root = name;
            for _ in 0..self.partitions.children.len() {
                let Some((parent, ..)) = self.partitions.children.get(root) else {
                    break;
                };
                root = parent;
            }
            if let (Some(&id), Some(&parent)) =
                (self.relation_oids.get(name), self.relation_oids.get(root))
            {
                roots.insert(id, parent);
            }
        }
        for (owner, table) in &self.tables {
            for index in table.index_names() {
                if !self.partitioned(owner) && !self.partitions.indexes.contains_key(index) {
                    continue;
                }
                let mut root = index;
                for _ in 0..self.partitions.indexes.len() {
                    let Some(parent) = self.partitions.indexes.get(root) else {
                        break;
                    };
                    root = parent;
                }
                if let (Some(&id), Some(&parent)) =
                    (self.relation_oids.get(index), self.relation_oids.get(root))
                {
                    roots.insert(id, parent);
                }
            }
        }
        roots
    }
    pub(in crate::sql) fn partitioned_index(&self, index: &str) -> bool {
        self.tables
            .iter()
            .any(|(name, t)| self.partitioned(name) && t.index_names().any(|i| i == index))
    }
    pub(in crate::sql) fn check_partition_reindex_block(
        &self,
        statement: &Statement,
    ) -> Result<()> {
        let (kind, name) = match statement {
            Statement::HashMaintenance(n, None) if self.partitioned_index(&n.name) => ("index", n),
            Statement::ReindexTable(n, false, _) if self.partitioned(&n.name) => ("table", n),
            _ => return Ok(()),
        };
        if !name.public_visible() {
            return Ok(());
        }
        let mut error = SqlError::new(
            "25001",
            format!(
                "REINDEX {} cannot run inside a transaction block",
                kind.to_ascii_uppercase()
            ),
        );
        error.context = Some(
            format!(
                r#"while reindexing partitioned {kind} "public.{}""#,
                name.name
            )
            .into(),
        );
        Err(error)
    }

    fn index_owner(&self, name: &str) -> Result<(&str, IndexKey<'_>)> {
        for (owner, t) in &self.tables {
            if let Some(key) = t.primary_key.as_ref().filter(|k| k.name == name) {
                return Ok((
                    owner,
                    IndexKey::Primary(&key.columns, &key.include, key.deferred),
                ));
            }
            if let Some(key) = t.unique_indexes.iter().find(|i| i.name == name) {
                if !key.simple_partition_key() {
                    return Err(SqlError::new(
                        "0A000",
                        "only simple partition index keys are supported",
                    ));
                }
                return Ok((owner, IndexKey::Unique(&key.columns)));
            }
            if let Some(key) = t.ordered_indexes.iter().find(|i| i.name.as_ref() == name) {
                if key.predicate.is_some() || key.include.is_some() || key.expressions.is_some() {
                    return Err(SqlError::new(
                        "0A000",
                        "only simple partition index keys are supported",
                    ));
                }
                return Ok((
                    owner,
                    IndexKey::Ordinary(&key.columns, key.order.as_deref()),
                ));
            }
        }
        Err(SqlError::new(
            "42P01",
            format!("index {name} does not exist"),
        ))
    }
    pub(super) fn validate_index_partitions(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        for (child, parent) in &self.partitions.indexes {
            let (owner, index) = self.index_owner(child)?;
            let (root, base) = self.index_owner(parent)?;
            if self
                .partitions
                .children
                .get(owner)
                .is_none_or(|(p, ..)| p != root)
            {
                return Err(SqlError::new(
                    "55000",
                    "index is not on a partition of the parent table",
                ));
            }
            if !seen.insert((parent, owner)) {
                return Err(SqlError::new(
                    "55000",
                    "another index is already attached for partition",
                ));
            }
            let slots = &self.tables[owner].inherited_slots;
            let matches = |a: &[usize], b: &[usize]| {
                a.iter()
                    .map(|&i| slots.get(i).map_or(i, |&n| usize::from(n)))
                    .eq(b.iter().copied())
            };
            let compatible = match (base, index) {
                (IndexKey::Unique(a), IndexKey::Unique(b)) => matches(a, b),
                (IndexKey::Primary(a, ai, ad), IndexKey::Primary(b, bi, bd)) => {
                    ad == bd && matches(a, b) && matches(ai, bi)
                }
                (IndexKey::Ordinary(a, ao), IndexKey::Ordinary(b, bo)) => ao == bo && matches(a, b),
                _ => false,
            };
            if !compatible {
                return Err(SqlError::new(
                    "42P17",
                    format!("cannot attach index \"{child}\" as a partition of index \"{parent}\""),
                )
                .detail("The index definitions do not match."));
            }
        }
        Ok(())
    }
    pub(super) fn partition_index_valid(&self, owner: &str, index: &str) -> bool {
        if !self.partitioned(owner) {
            return true;
        }
        let mut queue = vec![(owner, index)];
        let mut visited = 0;
        while let Some((parent, key)) = queue.pop() {
            visited += 1;
            if visited > self.tables.len() {
                return false;
            }
            for (child, (p, ..)) in &self.partitions.children {
                if parent != p {
                    continue;
                }
                let Some(t) = self.tables.get(child) else {
                    return false;
                };
                let Some(next) = t
                    .index_names()
                    .find(|i| self.partitions.indexes.get(*i).is_some_and(|k| k == key))
                else {
                    return false;
                };
                if self.partitioned(child) {
                    queue.push((child, next));
                }
            }
        }
        true
    }
    pub(super) fn attach_index(
        &mut self,
        parent: RelationName,
        child: RelationName,
        context: EvaluationContext,
    ) -> Result<Output> {
        for n in [&parent, &child] {
            require_writable_with_path(n, context.search_path, "index")?;
            let (owner, _) = self.index_owner(&n.name)?;
            if let Some(actor) = context.role_oid {
                self.check_relation_owner(actor, owner, "table")?;
            }
        }
        let mut candidate = self.clone();
        if let Some(old) = candidate
            .partitions
            .indexes
            .insert(child.name, parent.name.clone())
        {
            if old != parent.name {
                return Err(SqlError::new(
                    "55000",
                    "index already attached to a different parent",
                ));
            }
        }
        candidate.class_catalog.take();
        candidate.column_catalogs = Default::default();
        candidate.validate()?;
        *self = candidate;
        Ok(Output::command("ALTER INDEX"))
    }
}
