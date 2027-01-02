use super::*;
use crate::sql::parser::ColumnDefinition;

const MAX_PARENTS: usize = 8;

pub(super) fn bytes(parents: &[String]) -> usize {
    parents.iter().map(|p| p.len() + size_of::<String>()).sum()
}

fn conflicting(name: &str) -> SqlError {
    SqlError::new("42804", format!("column \"{name}\" has a type conflict"))
}

pub(super) fn columns(
    catalog: &Catalog,
    local: Vec<ColumnDefinition>,
    parents: Vec<RelationName>,
    compression: &mut Vec<(String, String)>,
    path: crate::sql::SearchPath,
    notices: &mut Vec<crate::sql::Notice>,
) -> Result<(Vec<ColumnDefinition>, Vec<String>)> {
    if parents.is_empty() {
        return Ok((local, Vec::new()));
    }
    if parents.len() > MAX_PARENTS {
        return Err(limit("too many inheritance parents"));
    }
    let mut inherited_pglz = BTreeSet::new();
    let mut names = Vec::new();
    let mut result: Vec<ColumnDefinition> = Vec::new();
    for parent in parents {
        require_writable_with_path(&parent, path, "relation")?;
        if names.contains(&parent.name) {
            return Err(SqlError::new(
                "42P07",
                format!("relation \"{parent}\" would be inherited from more than once"),
            ));
        }
        if catalog.views.contains_key(&parent.name) || catalog.sequences.contains_key(&parent.name)
        {
            return Err(SqlError::new(
                "42809",
                format!("\"{parent}\" is not a table"),
            ));
        }
        let table = table_with_path(catalog, &parent, path)?;
        if !table.defaults.values().all(|d| {
            matches!(d.generation, Some(Generation::Stored(_)))
                || (catalog.partitioned(&parent.name) && d.plain_random())
        }) {
            return Err(SqlError::new(
                "0A000",
                "unsupported inherited default expression",
            ));
        }
        names.push(parent.name);
        for (i, column) in table.columns.iter().enumerate() {
            if table
                .options
                .as_ref()
                .is_some_and(|opts| opts.pglz.contains(&i))
            {
                inherited_pglz.insert(column.name.clone());
            }
            let required = table.inherited_requirement(i).then(|| {
                table
                    .not_null_names
                    .as_ref()
                    .and_then(|m| m.get(&i))
                    .cloned()
            });
            if let Some(existing) = result.iter_mut().find(|def| def.0 == column.name) {
                notices.push(crate::sql::SqlError::new(
                    "00000",
                    format!(
                        "merging multiple inherited definitions of column \"{}\"",
                        column.name
                    ),
                ));
                if existing.1 != column.ty {
                    return Err(conflicting(&column.name));
                }
                existing.2 = existing.2.take().or(required);
            } else {
                let default = table
                    .defaults
                    .get(&i)
                    .filter(|d| d.plain_random())
                    .map(|_| Expr {
                        position: 1,
                        kind: crate::sql::parser::ExprKind::Call("random".into(), vec![]),
                    });
                result.push((column.name.clone(), column.ty, required, default));
            }
        }
    }
    let mut seen = BTreeSet::new();
    for (position, (name, ty, required, default)) in local.into_iter().enumerate() {
        if !seen.insert(name.clone()) {
            return Err(SqlError::new(
                "42701",
                format!("column \"{name}\" specified more than once"),
            ));
        }
        if let Some(index) = result.iter().position(|def| def.0 == name) {
            let prefix = if position == index { "" } else { "moving and " };
            notices.push(crate::sql::SqlError::new(
                "00000",
                format!("{prefix}merging column \"{name}\" with inherited definition"),
            ));
            let existing = &mut result[index];
            if existing.1 != ty {
                return Err(conflicting(&name));
            }
            if inherited_pglz.contains(&name)
                && let Some((_, method)) = compression.iter().find(|(column, _)| column == &name)
            {
                if method != "pglz" {
                    return Err(SqlError::new(
                        "42804",
                        format!("column \"{name}\" has a compression method conflict"),
                    )
                    .detail(format!("pglz versus {method}")));
                }
                inherited_pglz.remove(&name);
            }
            existing.2 = required.or(existing.2.take());
            existing.3 = default;
        } else {
            result.push((name, ty, required, default));
        }
    }
    compression.extend(
        inherited_pglz
            .into_iter()
            .map(|column| (column, "pglz".into())),
    );
    Ok((result, names))
}

pub(super) fn definitions(
    catalog: &Catalog,
    parents: &[String],
    local: &BTreeSet<String>,
    checks: &mut Vec<crate::sql::parser::CheckDefinition>,
    defaults: &mut BTreeMap<String, defaults::StoredDefault>,
    notices: &mut Vec<crate::sql::Notice>,
) -> Result<BTreeSet<String>> {
    let mut inherited = BTreeSet::new();
    for name in parents {
        let table = &catalog.tables[name];
        for (&i, default) in &table.defaults {
            if !matches!(default.generation, Some(Generation::Stored(_))) {
                continue;
            }
            let column = &table.columns[i].name;
            if local.contains(column) || defaults.contains_key(column) {
                return Err(SqlError::new(
                    "0A000",
                    "redeclared inherited generated columns are unsupported",
                ));
            }
            let mut copy = default.clone();
            copy.oid = None;
            defaults.insert(column.clone(), copy);
        }
        for (label, sql) in &table.checks {
            let identity = &table.constraint_oids[label];
            if identity.no_inherit {
                continue;
            }
            if let Some(local) = checks.iter().find(|def| def.name.as_ref() == Some(label)) {
                if local.sql != *sql || local.unenforced != identity.unenforced || local.no_inherit
                {
                    return Err(SqlError::new(
                        "0A000",
                        "incompatible inherited CHECK definitions",
                    ));
                }
                if !inherited.contains(label) {
                    notices.push(SqlError::new(
                        "00000",
                        format!("merging constraint \"{label}\" with inherited definition"),
                    ));
                }
                continue;
            }
            inherited.insert(label.clone());
            checks.push(crate::sql::parser::CheckDefinition {
                name: Some(label.clone()),
                sql: sql.clone(),
                unenforced: identity.unenforced,
                no_inherit: false,
            });
        }
    }
    Ok(inherited)
}

pub(super) fn validate(catalog: &Catalog) -> Result<()> {
    let invalid = || limit("invalid stored inheritance metadata");
    for (name, child) in &catalog.tables {
        if child.checks.iter().any(|(label, sql)| {
            child.constraint_oids.get(label).is_some_and(|id| !id.local)
                && !child.parents.iter().any(|parent| {
                    catalog.tables.get(parent).and_then(|t| t.checks.get(label)) == Some(sql)
                })
        }) {
            return Err(invalid());
        }
        if child.parents.is_empty() {
            if !child.inherited_slots.is_empty() || !child.declared_local.is_empty() {
                return Err(invalid());
            }
            continue;
        }
        // INHERITS is only supported at creation. Strictly older parent OIDs
        // rule out cycles without a recursive traversal during recovery.
        let oid = catalog.relation_oids.get(name).ok_or_else(invalid)?;
        if child.parents.len() > MAX_PARENTS
            || child
                .declared_local
                .windows(2)
                .any(|pair| pair[0] >= pair[1])
            || child
                .declared_local
                .last()
                .is_some_and(|&i| usize::from(i) >= child.columns.len())
        {
            return Err(invalid());
        }
        let mut seen = BTreeSet::new();
        let mut columns = BTreeMap::new();
        for parent in &child.parents {
            if !seen.insert(parent) || catalog.relation_oids.get(parent).ok_or_else(invalid)? >= oid
            {
                return Err(invalid());
            }
            let table = catalog.tables.get(parent).ok_or_else(invalid)?;
            if table.defaults.iter().any(|(&i, d)| {
                if matches!(d.generation, Some(Generation::Stored(_))) {
                    let Some(source) = table.columns.get(i) else {
                        return true;
                    };
                    return child
                        .columns
                        .iter()
                        .position(|c| c.name == source.name)
                        .and_then(|j| child.defaults.get(&j))
                        .is_none_or(|other| other.generation != d.generation);
                }
                !catalog.partitioned(parent) || !d.plain_random()
            }) || table.checks.iter().any(|(label, sql)| {
                if table
                    .constraint_oids
                    .get(label)
                    .is_some_and(|id| id.no_inherit)
                {
                    return false;
                }
                child.checks.get(label) != Some(sql)
                    || child.constraint_oids.get(label).is_none_or(|id| {
                        id.no_inherit
                            || table
                                .constraint_oids
                                .get(label)
                                .is_none_or(|parent| id.unenforced != parent.unenforced)
                    })
            }) {
                return Err(invalid());
            }
            for (i, column) in table.columns.iter().enumerate() {
                let next = columns.len();
                let ordinal = *columns.entry(&column.name).or_insert(next);
                let index = if child.inherited_slots.is_empty() {
                    ordinal
                } else {
                    usize::from(*child.inherited_slots.get(ordinal).ok_or_else(invalid)?)
                };
                let target = child.columns.get(index).ok_or_else(invalid)?;
                if column.name != target.name
                    || column.ty != target.ty
                    || table.inherited_requirement(i) && !child.not_null.contains(&index)
                {
                    return Err(invalid());
                }
            }
        }
        if !child.inherited_slots.is_empty() && child.inherited_slots.len() != columns.len() {
            return Err(invalid());
        }
    }
    Ok(())
}

impl Catalog {
    pub(super) fn has_children(&self, name: &str) -> bool {
        self.tables
            .values()
            .any(|table| table.parents.iter().any(|p| p == name))
    }

    pub(super) fn descendants(&self, name: &str) -> Vec<&str> {
        let mut queue = Vec::new();
        let mut seen = BTreeSet::new();
        let mut current = name;
        let mut cursor = 0;
        loop {
            let start = queue.len();
            for (child, table) in &self.tables {
                if table.parents.iter().any(|p| p == current) && seen.insert(child) {
                    queue.push(child.as_str());
                }
            }
            queue[start..].sort_by_key(|n| self.relation_oids.get(*n));
            let Some(&next) = queue.get(cursor) else {
                break;
            };
            current = next;
            cursor += 1;
        }
        queue
    }
}

pub(super) struct Part<'a> {
    tableoid: Option<u32>,
    pub(super) table: &'a Table,
    pub(super) name: String,
    pub(super) restriction: Option<(usize, bool)>,
    generation: generated::Plan,
    pub(super) indexes: Vec<usize>,
}

// Partition scans visit each branch in bound order. Keep ordinary
// inheritance traversal and catalog operations in relation order.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ScanBound<'a> {
    Tuple(&'a [crate::sql::parser::RangeDatum]),
    Text(&'a str),
    Number(i64),
    Null,
    Default,
}

impl Catalog {
    fn scan_path<'a>(&'a self, mut child: &'a str, root: &str) -> Vec<ScanBound<'a>> {
        let mut path = Vec::new();
        while child != root && path.len() < self.partitions.children.len() {
            let Some((parent, lower, upper)) = self.partitions.children.get(child) else {
                break;
            };
            let bound = if self.partitions.roots.contains_key(parent) {
                ScanBound::Number(*upper) // hash remainder
            } else if self.partitions.defaults.contains(child) {
                ScanBound::Default
            } else if let Some(tuple) = self.partitions.tuple_bounds.get(child) {
                ScanBound::Tuple(&tuple.lower)
            } else if let Some(bounds) = self.partitions.text_bounds.get(child) {
                bounds
                    .iter()
                    .flatten()
                    .min()
                    .map_or(ScanBound::Null, |s| ScanBound::Text(s))
            } else {
                ScanBound::Number(*lower)
            };
            path.push(bound);
            child = parent;
        }
        path.reverse();
        path
    }
}

pub(super) fn source<'a>(
    catalog: &'a Catalog,
    name: &str,
    root: &'a Table,
    only: bool,
) -> Result<SourceKind<'a>> {
    let children = if only {
        Vec::new()
    } else {
        let mut children = catalog.descendants(name);
        if catalog.partitioned(name) {
            children.sort_by_cached_key(|child| catalog.scan_path(child, name));
        }
        children
    };
    let generation = generated::Plan::compile(&root.columns, &root.defaults)?;
    if children.is_empty() && !generation.has_virtual() && !catalog.partitioned(name) {
        return Ok(SourceKind::Table(root, name.into()));
    }
    let mut parts = vec![Part {
        table: root,
        tableoid: None,
        name: name.into(),
        restriction: None,
        generation,
        indexes: (0..root.columns.len()).collect(),
    }];
    // Declarative partitions route all writes to physical leaves.
    // Ordinary inheritance parents still contribute their own tuples.
    if catalog.partitioned(name) {
        parts.clear();
    }
    for child in children {
        if catalog.partitioned(child) {
            continue;
        }
        let table = &catalog.tables[child];
        let indexes = root
            .columns
            .iter()
            .map(|col| {
                table
                    .columns
                    .iter()
                    .position(|c| c.name == col.name && c.ty == col.ty)
                    .ok_or_else(|| limit("invalid inherited column"))
            })
            .collect::<Result<Vec<_>>>()?;
        parts.push(Part {
            tableoid: None,
            table,
            name: child.into(),
            restriction: None,
            generation: generated::Plan::default(),
            indexes,
        });
    }
    Ok(SourceKind::Inherited(parts))
}

// Upgrade a physical input to carry the OID of each row's actual relation.
// A derived input exposes only its selected columns.
pub(super) fn with_tableoid(plan: &mut SourcePlan<'_>, catalog: &Catalog) -> Result<()> {
    if let SourceKind::Table(table, name) = &plan.kind {
        if !catalog.tables.contains_key(name) {
            return Err(SqlError::new(
                "0A000",
                "FULL JOIN USING requires physical or derived tables",
            ));
        }
        plan.kind = SourceKind::Inherited(vec![Part {
            table,
            name: name.clone(),
            tableoid: None,
            restriction: None,
            generation: generated::Plan::default(),
            indexes: (0..table.columns.len()).collect(),
        }]);
    }
    match &mut plan.kind {
        SourceKind::Derived(_, false) => Ok(()),
        SourceKind::Inherited(parts) => {
            for part in parts {
                part.tableoid = Some(
                    *catalog
                        .relation_oids
                        .get(&part.name)
                        .ok_or_else(|| limit("missing table OID"))?,
                );
            }
            plan.columns.push(Column {
                qualifier: plan.columns.first().and_then(|c| c.qualifier.clone()),
                name: "tableoid".into(),
                ty: Type::Oid,
            });
            Ok(())
        }
        _ => Err(SqlError::new(
            "0A000",
            "FULL JOIN USING requires physical or derived tables",
        )),
    }
}

pub(super) fn rows(parts: &[Part<'_>]) -> Result<Vec<Vec<Value>>> {
    scan(parts, None)
}

pub(super) fn scan(
    parts: &[Part<'_>],
    sample: Option<&sample::Sampler>,
) -> Result<Vec<Vec<Value>>> {
    let mut rows = Vec::new();
    let mut bytes = 0usize;
    for part in parts {
        let layout = sample.map(|_| part.table.layout());
        for (index, row) in part.table.rows.iter().enumerate() {
            if let (Some(sampler), Some(layout)) = (sample, &layout) {
                if !sampler.accept(layout.live[index]) {
                    continue;
                }
            }
            if rows.len() == MAX_ROWS {
                return Err(limit("inheritance scan row limit exceeded"));
            }
            let mut projected = Vec::with_capacity(part.indexes.len());
            for &index in &part.indexes {
                let value = &row[index];
                bytes = bytes
                    .checked_add(value.bytes())
                    .filter(|n| *n <= MAX_BYTES)
                    .ok_or_else(|| limit("inheritance scan memory limit exceeded"))?;
                projected.push(value.clone());
            }
            part.generation.project(&mut projected, true)?;
            if let Some(oid) = part.tableoid {
                let value = Value::Integer(i64::from(oid));
                bytes = write::budget(bytes, value.bytes())?;
                projected.push(value);
            }
            if part
                .restriction
                .is_none_or(|(i, negate)| (projected[i] == Value::Null) != negate)
            {
                rows.push(projected);
            }
        }
    }
    Ok(rows)
}

#[test]
fn recovery_rejects_invalid_parentage() {
    let mut catalog = Catalog::default();
    for sql in [
        "CREATE TABLE parent (x int, y text)",
        "CREATE TABLE child (z int) INHERITS (parent)",
    ] {
        crate::sql::run(sql, &mut catalog).unwrap();
    }
    catalog.validate().unwrap();
    for parents in [vec!["missing"], vec!["parent", "parent"], vec!["child"]] {
        let mut bad = catalog.clone();
        bad.tables.get_mut("child").unwrap().parents =
            parents.into_iter().map(String::from).collect();
        assert!(bad.validate().is_err());
    }
    catalog.tables.get_mut("child").unwrap().columns.swap(0, 1);
    assert!(catalog.validate().is_err());
}

// Administration stages the entire hierarchy in one catalog snapshot. Validate
// ownership and dependencies for each affected relation before publishing it.
impl Catalog {
    fn column_target(
        &self,
        name: &str,
        actor: u32,
        adding: bool,
        typed_error: &str,
    ) -> Result<&Table> {
        self.check_relation_owner(actor, name, "table")?;
        let table = self
            .tables
            .get(name)
            .ok_or_else(|| SqlError::new("42809", "expected a table"))?;
        if self.enum_types().base.tables.contains_key(name) {
            return Err(SqlError::new("42809", typed_error));
        }
        if self.materialized(name)
            || (!adding
                && (self.partitioned(name) || table.parents.iter().any(|p| self.partitioned(p))))
            || !table.triggers.is_empty()
            || !table.rules.is_empty()
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported column change dependencies",
            ));
        }
        Ok(table)
    }

    pub(super) fn rename_column(
        &mut self,
        root: &str,
        old: &str,
        new: &str,
        only: bool,
        actor: u32,
    ) -> Result<()> {
        self.column_target(root, actor, false, "cannot rename column of typed table")?;
        if system_column(old) {
            return Err(SqlError::new(
                "0A000",
                format!("cannot rename system column \"{old}\""),
            ));
        }
        check_name(new)?;
        if only && self.has_children(root) {
            return Err(SqlError::new(
                "42P16",
                format!("inherited column \"{old}\" must be renamed in child tables too"),
            ));
        }
        // PostgreSQL validates descendants in inheritance order before
        // processing the root, which determines the first reported conflict.
        let mut targets: Vec<_> = self
            .descendants(root)
            .into_iter()
            .map(str::to_owned)
            .collect();
        targets.push(root.to_owned());
        let affected: BTreeSet<_> = targets.iter().collect();
        for name in &targets {
            let table =
                self.column_target(name, actor, false, "cannot rename column of typed table")?;
            if !table.columns.iter().any(|c| c.name == old) {
                return Err(SqlError::new(
                    "42703",
                    format!("column \"{old}\" does not exist"),
                ));
            }
            if table.parents.iter().any(|p| {
                !affected.contains(p) && self.tables[p].columns.iter().any(|c| c.name == old)
            }) {
                return Err(SqlError::new(
                    "42P16",
                    format!("cannot rename inherited column \"{old}\""),
                ));
            }
            if table.columns.iter().any(|c| c.name == new) {
                return Err(duplicate(name, new));
            }
        }
        // Name errors do not require rewriting any dependent object.
        // Validate rewrite support only after the entire hierarchy binds.
        for name in &targets {
            self.require_no_view_dependents(name)?;
            let table = &self.tables[name];
            if !table.checks.is_empty()
                || !table.defaults.is_empty()
                || table.index_names().next().is_some()
            {
                return Err(SqlError::new(
                    "0A000",
                    "cannot rename columns with these dependencies",
                ));
            }
        }
        for name in targets {
            let table = self.tables.get_mut(&name).unwrap();
            let column = table.columns.iter_mut().find(|c| c.name == old).unwrap();
            column.name = new.into();
        }
        Ok(())
    }

    pub(super) fn add_column(
        &mut self,
        root: &str,
        column: &str,
        ty: Type,
        only: bool,
        actor: u32,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<()> {
        if !matches!(
            ty,
            Type::Text
                | Type::Character(_)
                | Type::Int4
                | Type::Int8
                | Type::Int2
                | Type::Bool
                | Type::Float8
        ) {
            return Err(SqlError::new("0A000", "unsupported ADD COLUMN type"));
        }
        check_name(column)?;
        let mut pending = vec![root.to_owned()];
        let mut children = BTreeSet::new();
        while let Some(name) = pending.pop() {
            if name != root {
                children.insert(name.clone());
            }
            let table =
                self.column_target(&name, actor, true, "cannot add column to typed table")?;
            self.require_no_view_dependents(&name)?;
            if name == root && table.parents.iter().any(|p| self.partitioned(p)) {
                return Err(SqlError::new("42809", "cannot add column to a partition"));
            }
            if let Some(existing) = table.columns.iter().find(|c| c.name == column) {
                if name == root {
                    return Err(duplicate(root, column));
                }
                if existing.ty != ty {
                    return Err(SqlError::new(
                        "42804",
                        format!(
                            "child table \"{name}\" has different type for column \"{column}\""
                        ),
                    ));
                }
                notices.push(SqlError::new(
                    "00000",
                    format!("merging definition of column \"{column}\" for child \"{name}\""),
                ));
                // Its descendants already inherit this definition. In a
                // diamond only the first incoming edge needs to recurse.
                continue;
            }
            if table.columns.len() >= MAX_COLUMNS || table.attribute_count() >= 1600 {
                return Err(limit("catalog capacity exceeded"));
            }
            let start = pending.len();
            pending.extend(
                self.tables
                    .iter()
                    .filter(|(_, child)| child.parents.contains(&name))
                    .map(|(n, _)| n.clone()),
            );
            if only && pending.len() != start {
                return Err(SqlError::new(
                    "42P16",
                    "column must be added to child tables too",
                ));
            }
            pending[start..].sort_by_key(|n| std::cmp::Reverse(self.relation_oids[n]));
            let t = self.tables.get_mut(&name).unwrap();
            if name == root && !t.parents.is_empty() {
                t.declared_local.push(t.columns.len() as u8);
            }
            t.columns.push(Column {
                name: column.into(),
                qualifier: Some(name.clone()),
                ty,
            });
            t.rows = t
                .rows
                .iter()
                .cloned()
                .map(|mut row| {
                    row.push(Value::Null);
                    row
                })
                .collect::<Vec<_>>()
                .into();
            t.null_counts = None;
            self.ensure_toast(&name)?;
        }
        // Recompute once all incoming edges are complete. Appending after
        // local columns can move an inherited field out of the prefix.
        for name in children {
            self.refresh_inherited_slots(&name)?;
        }
        Ok(())
    }

    pub(super) fn refresh_inherited_slots(&mut self, name: &str) -> Result<()> {
        let child = &self.tables[name];
        let mut seen = BTreeSet::new();
        let mut slots = Vec::new();
        for parent in &child.parents {
            for c in &self.tables[parent].columns {
                if seen.insert(&c.name) {
                    let slot = child
                        .columns
                        .iter()
                        .position(|other| other.name == c.name)
                        .ok_or_else(|| limit("missing inherited column"))?;
                    slots.push(
                        u8::try_from(slot)
                            .map_err(|_| limit("invalid inherited column position"))?,
                    );
                }
            }
        }
        if slots
            .iter()
            .enumerate()
            .all(|(i, &slot)| i == usize::from(slot))
        {
            slots.clear();
        }
        self.tables.get_mut(name).unwrap().inherited_slots = slots;
        Ok(())
    }
}

pub(super) fn system_column(name: &str) -> bool {
    matches!(
        name,
        "ctid" | "xmin" | "xmax" | "cmin" | "cmax" | "tableoid"
    )
}

fn check_name(name: &str) -> Result<()> {
    if system_column(name) {
        return Err(SqlError::new(
            "42701",
            format!("column name \"{name}\" conflicts with a system column name"),
        ));
    }
    Ok(())
}

fn duplicate(table: &str, column: &str) -> SqlError {
    SqlError::new(
        "42701",
        format!("column \"{column}\" of relation \"{table}\" already exists"),
    )
}
