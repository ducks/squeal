use super::*;
use crate::sql::parser::{IndexKind, TableKey};

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum Kind {
    Unique,
    Exclusion,
}

pub(super) fn add(
    catalog: &mut Catalog,
    name: RelationName,
    mut spec: TableKey,
    context: EvaluationContext,
) -> Result<Output> {
    require_writable_with_path(&name, context.search_path, "table")?;
    let t = table(catalog, &name)?;
    let owner = &name.name;
    if catalog.partitioned(owner) && spec.using_index.is_some() {
        return Err(SqlError::new(
            "0A000",
            "ALTER TABLE / ADD CONSTRAINT USING INDEX is not supported on partitioned tables",
        ));
    }
    if catalog.partitioned(owner) || catalog.partitions.children.contains_key(owner) {
        if spec.primary
            || spec.exclusion
            || spec.deferrable
            || spec.using_index.is_some()
            || !spec.include.is_empty()
            || catalog.has_children(owner)
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported partition constraint options",
            ));
        }
        if catalog.partitioned(owner)
            && (catalog.partitions.range_offsets.contains_key(owner)
                || catalog.partitions.divisors.contains_key(owner)
                || catalog.partitions.text_keys.get(owner) == Some(&true)
                || catalog
                    .range_keys
                    .get(owner)
                    .is_none_or(|keys| keys.iter().any(|k| !spec.columns.contains(k))))
        {
            return Err(SqlError::new(
                "0A000",
                "unique constraint on partitioned table must include all partitioning columns",
            ));
        }
    } else if !t.parents.is_empty() || catalog.has_children(owner) {
        return Err(SqlError::new(
            "0A000",
            "inherited table keys are unsupported",
        ));
    }
    let mut staged = catalog.clone();
    if let Some(previous) = spec.drop_constraint.take() {
        if t.primary_key
            .as_ref()
            .is_none_or(|key| key.name != previous)
        {
            return Err(SqlError::new(
                "0A000",
                "only replacement of an existing primary key is supported",
            ));
        }
        primary_key::drop(&mut staged, name.clone(), previous, context)?;
    }
    let mut adopted = None;
    if let Some(existing) = &spec.using_index {
        let index = t
            .unique_indexes
            .iter()
            .find(|i| &i.name == existing)
            .ok_or_else(|| SqlError::new("42809", "expected a unique index on this table"))?;
        if spec.primary && index.nulls_not_distinct {
            return Err(SqlError::new(
                "42P16",
                "primary keys cannot use NULLS NOT DISTINCT indexes",
            ));
        }
        if index.constraint.is_some()
            || !index.matches_key(&index.columns)
            || index.nulls_not_distinct
        {
            return Err(SqlError::new("0A000", "cannot adopt this index"));
        }
        if let Some(pos) = (0..index.columns.len()).find(|&i| {
            index
                .order
                .as_ref()
                .is_some_and(|keys| keys[i].descending || keys[i].nulls_first)
                || [
                    &index.c_collation,
                    &index.posix_collation,
                    &index.pattern_keys,
                ]
                .into_iter()
                .flatten()
                .any(|keys| keys.contains(&i))
        }) {
            let error = SqlError::new(
                "42809",
                format!(
                    r#"index "{existing}" column number {} does not have default sorting behavior"#,
                    pos + 1
                ),
            )
            .detail("Cannot create a primary key or unique constraint using such an index.");
            return Err(match spec.position {
                Some(position) => error.at(position),
                None => error,
            });
        }
        let names = |cols: &[usize]| cols.iter().map(|&i| t.columns[i].name.clone()).collect();
        let requested = spec.name.get_or_insert_with(|| existing.clone());
        if requested != existing {
            if staged.relation_name_in_use(requested) {
                return Err(SqlError::new(
                    "42P07",
                    format!(r#"relation "{requested}" already exists"#),
                ));
            }
            if t.clustered() == Some(existing) {
                staged
                    .tables
                    .get_mut(owner)
                    .unwrap()
                    .options
                    .as_mut()
                    .unwrap()
                    .clustered = Some(requested.clone().into());
            }
            if t.replica_index() == Some(existing) {
                return Err(SqlError::new(
                    "0A000",
                    "renaming a replica identity index is unsupported",
                ));
            }
            catalog.require_no_view_dependents(existing)?;
            if !spec.primary {
                let oid = staged
                    .relation_oids
                    .remove(existing)
                    .ok_or_else(|| limit("missing unique index identity"))?;
                staged.relation_oids.insert(requested.clone(), oid);
                let entry = staged
                    .tables
                    .get_mut(owner)
                    .unwrap()
                    .unique_indexes
                    .iter_mut()
                    .find(|i| &i.name == existing)
                    .expect("resolved unique index");
                entry.name.clone_from(requested);
            }
        }
        spec.columns = names(&index.columns);
        spec.include = names(&index.include);
        if spec.primary {
            adopted = staged.relation_oids.remove(existing);
            staged
                .tables
                .get_mut(owner)
                .unwrap()
                .unique_indexes
                .retain(|i| &i.name != existing);
        }
    }
    let label = if spec.primary {
        staged.primary_key_name(&name, spec.name.as_deref())?
    } else if let Some(label) = spec.name {
        label
    } else {
        let addition = spec
            .columns
            .iter()
            .chain(&spec.include)
            .cloned()
            .collect::<Vec<_>>()
            .join("_");
        let suffix = if spec.exclusion { "excl" } else { "key" };
        (0..=staged.relation_oids.len())
            .map(|i| {
                let s = if i == 0 {
                    suffix.to_owned()
                } else {
                    format!("{suffix}{i}")
                };
                generated_object_name(owner, &addition, &s)
            })
            .find(|n| !staged.relation_oids.contains_key(n))
            .ok_or_else(|| limit("constraint name search exhausted"))?
    };
    if t.constraint_oids.contains_key(&label) {
        return Err(SqlError::new("42710", "duplicate constraint name"));
    }
    let mut seen = BTreeSet::new();
    for col in spec.columns.iter().chain(&spec.include) {
        if !seen.insert(col) {
            return Err(SqlError::new("42701", "column appears twice in constraint"));
        }
    }
    if spec.primary {
        let include = spec
            .include
            .iter()
            .map(|col| {
                t.columns
                    .iter()
                    .position(|c| &c.name == col)
                    .ok_or_else(|| {
                        SqlError::new("42703", format!("column \"{col}\" does not exist"))
                    })
            })
            .collect::<Result<Vec<_>>>()?;
        primary_key::add(
            &mut staged,
            name.clone(),
            Some(label.clone()),
            spec.columns,
            context,
        )?;
        if let Some(oid) = adopted {
            staged.relation_oids.insert(label.clone(), oid);
        }
        staged
            .tables
            .get_mut(owner)
            .unwrap()
            .primary_key
            .as_mut()
            .unwrap()
            .include = include;
    } else {
        if spec.using_index.is_none() {
            let kind = unique_index(spec.include.len());
            spec.columns.extend(spec.include);
            index::create(
                &mut staged,
                Some(label.clone()),
                name.clone(),
                spec.columns,
                kind,
                context,
            )?;
        }
        let index = staged
            .tables
            .get_mut(owner)
            .unwrap()
            .unique_indexes
            .iter_mut()
            .find(|i| i.name == label)
            .unwrap();
        index.constraint = Some(if spec.exclusion {
            Kind::Exclusion
        } else {
            Kind::Unique
        });
    }
    staged.refresh_constraints(owner)?;
    if spec.deferrable {
        staged
            .tables
            .get_mut(owner)
            .unwrap()
            .constraint_oids
            .get_mut(&label)
            .ok_or_else(|| limit("missing constraint identity"))?
            .deferrable = true;
    }
    staged.validate()?;
    *catalog = staged;
    Ok(Output::command("ALTER TABLE"))
}

pub(super) fn include(table: &Table, columns: &[usize]) -> String {
    if columns.is_empty() {
        return String::new();
    }
    let cols = columns
        .iter()
        .map(|&i| crate::sql::regclass::quote(&table.columns[i].name))
        .collect::<Vec<_>>()
        .join(", ");
    format!(" INCLUDE ({cols})")
}

pub(super) fn unique_index(include: usize) -> IndexKind {
    IndexKind::Unique {
        order: vec![],
        dedup: None,
        only: false,
        classes: vec![],
        include,
        c_collation: vec![],
        posix_collation: vec![],
        lower_keys: vec![],
        upper_keys: vec![],
        md5_keys: vec![],
        numeric_keys: vec![],
        date_keys: vec![],
        concat_keys: vec![],
        coalesce_keys: vec![],
        predicate: None,
        nulls_not_distinct: false,
    }
}
