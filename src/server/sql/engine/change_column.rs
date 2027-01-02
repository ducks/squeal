use super::*;

/// Rows use compact slots. PostgreSQL catalog numbers keep holes even when a
/// column of the same name is added again. Keep the old storage layout
/// independently of the type, which may itself be dropped later.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Dropped {
    pub slot: usize,
    pub len: i64,
    pub byval: bool,
    pub align: u8,
    pub storage: u8,
    pub collation: u32,
}

impl Table {
    pub(super) fn attribute_count(&self) -> usize {
        self.columns.len() + self.dropped_slots.len()
    }
    pub(super) fn physical_slot(&self, mut i: usize) -> usize {
        for d in &self.dropped_slots {
            if d.slot > i {
                break;
            }
            i += 1;
        }
        i
    }
    pub(super) fn validate_dropped(&self) -> Result<()> {
        let size = self.attribute_count();
        if size > 1600
            || self
                .dropped_slots
                .windows(2)
                .any(|w| w[0].slot >= w[1].slot)
            || self.dropped_slots.iter().any(|d| {
                d.slot >= size
                    || !matches!(d.align, b'c' | b'd' | b'i' | b's')
                    || !matches!(d.storage, b'p' | b'e' | b'm' | b'x')
                    || !matches!(d.len, -2 | -1 | 1..=32767)
                    || (d.byval && !matches!(d.len, 1 | 2 | 4 | 8))
            })
        {
            return Err(limit("invalid dropped attribute layout"));
        }
        Ok(())
    }
}

// Only ordinary heaps with no dependent expressions may be physically
// rewritten. Attribute offsets in every surviving index descriptor move with
// the compacted row.
pub(super) fn execute(
    catalog: &mut Catalog,
    name: RelationName,
    column: String,
    target: Option<(Type, Option<Box<Expr>>)>,
    only: bool,
    context: EvaluationContext,
) -> Result<Output> {
    require_writable_with_path(&name, context.search_path, "relation")?;
    table_with_path(catalog, &name, context.search_path)?;
    if target.is_none() && catalog.partitions.children.contains_key(&name.name) {
        return Err(SqlError::new(
            "42P16",
            format!(r#"cannot drop inherited column "{column}""#),
        ));
    }
    let tree = target.is_none() && catalog.partitioned(&name.name);
    if tree && only && catalog.has_children(&name.name) {
        return Err(SqlError::new(
            "42P16",
            "cannot drop column from only the partitioned table when partitions exist",
        )
        .hint("Do not specify the ONLY keyword."));
    }
    let mut staged = catalog.clone();
    if target.is_none()
        && let Some(t) = catalog.tables.get(&name.name)
        && let Some(&id) = catalog.relation_oids.get(&name.name)
        && let Some(i) = t.columns.iter().position(|c| c.name == column)
    {
        let key = t.physical_slot(i);
        staged
            .statistics
            .retain(|_, s| s.table != id || !s.keys.contains(&key));
    }
    let children = if tree {
        catalog.descendants(&name.name)
    } else {
        Vec::new()
    };
    for key in std::iter::once(name.name.as_str()).chain(children) {
        if let Some(actor) = context.role_oid {
            catalog.check_relation_owner(actor, key, "table")?;
        }
        if tree
            && catalog
                .range_keys
                .get(key)
                .is_some_and(|keys| keys.contains(&column))
        {
            return Err(SqlError::new(
                "42P16",
                format!(
                    r#"cannot drop column "{column}" because it is part of the partition key of relation "{key}""#
                ),
            ));
        }
        if tree && key != name.name && !catalog.partitions.children.contains_key(key) {
            return Err(SqlError::new(
                "0A000",
                "mixed inheritance column rewrites are unsupported",
            ));
        }
        rewrite(catalog, &mut staged, key, &column, target.clone(), tree)?;
        if key != name.name {
            staged.refresh_inherited_slots(key)?;
        }
    }
    staged.description_catalog.take();
    staged.validate()?;
    *catalog = staged;
    Ok(Output::command("ALTER TABLE"))
}

fn rewrite(
    catalog: &Catalog,
    staged: &mut Catalog,
    key: &str,
    column: &str,
    target: Option<(Type, Option<Box<Expr>>)>,
    tree: bool,
) -> Result<()> {
    let table = catalog
        .tables
        .get(key)
        .ok_or_else(|| SqlError::new("42809", "expected a table"))?;
    catalog.require_no_view_dependents(key)?;
    if let Some((_, id)) = catalog.enum_types().base.row_types.get(key) {
        for definition in catalog.routines.definitions.values() {
            let Some(sig) = &definition.sql else { continue };
            if sig
                .args
                .iter()
                .rev()
                .take(sig.literals.len())
                .any(|(_, ty)| *ty == Type::Composite(*id))
                || sig.constant_row(&definition.body, catalog.enum_types())? == Some(*id)
            {
                let context = EvaluationContext {
                    enums: Some(catalog.enum_types()),
                    ..Default::default()
                };
                let types = sig
                    .args
                    .iter()
                    .map(|(_, ty)| {
                        crate::sql::column_functions::format_type(ty.oid() as u32, None, context)
                    })
                    .collect::<Result<Vec<_>>>()?
                    .join(", ");
                return Err(SqlError::new(
                    "0A000",
                    format!(
                        r#"cannot alter table "{key}" because function {}({types}) uses its row type"#,
                        crate::sql::regclass::quote(&definition.name)
                    ),
                ));
            }
        }
        for (dependent, relation) in &catalog.tables {
            if let Some((&index, _)) = relation.defaults.iter().find(|(_, d)| d.uses_row(*id)) {
                return Err(SqlError::new(
                    "0A000",
                    format!(
                        r#"cannot alter table "{key}" because default value for column {} of table {dependent} uses its row type"#,
                        relation.columns[index].name
                    ),
                ));
            }
            for (constraint, sql) in &relation.checks {
                if checks::row_casts(sql, catalog.enum_types())?.contains(id) {
                    return Err(SqlError::new(
                        "0A000",
                        format!(
                            r#"cannot alter table "{key}" because constraint {constraint} on table {dependent} uses its row type"#
                        ),
                    ));
                }
            }
            if let Some(field) = relation
                .columns
                .iter()
                .find(|c| c.ty == Type::Composite(*id))
            {
                if target.is_some()
                    && !relation.rows.is_empty()
                    && let Some(attr) = table.columns.iter().position(|c| c.name == column)
                {
                    for index in &relation.ordered_indexes {
                        index.check_record_change(relation, catalog.enum_types(), *id, attr + 1)?;
                    }
                }
                return Err(SqlError::new(
                    "0A000",
                    format!(
                        "cannot alter table \"{key}\" because column \"{dependent}.{}\" uses its row type",
                        field.name
                    ),
                ));
            }
        }
        if target
            .as_ref()
            .is_none_or(|(ty, _)| !crate::sql::record::composite_field(*ty))
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported change to registered table row type",
            ));
        }
    }
    let i = table
        .columns
        .iter()
        .position(|c| c.name == column)
        .ok_or_else(|| {
            SqlError::new(
                "42703",
                format!("column \"{column}\" of relation \"{key}\" does not exist"),
            )
        })?;
    let oid = catalog.relation_oids[key];
    let bool_text = matches!(target, Some((Type::Text, None))) && table.columns[i].ty == Type::Bool;
    if table.constraint_oids.len()
        != table
            .unique_indexes
            .iter()
            .filter(|i| i.constraint.is_some())
            .count()
            + table.not_null.len()
            + usize::from(table.primary_key.is_some())
        || table.primary_key.as_ref().is_some_and(|key| {
            target.is_some() || key.columns.contains(&i) || key.include.contains(&i)
        })
        || (target.is_none()
            && !matches!(
                catalog
                    .namespaces
                    .acls
                    .column(oid, (table.physical_slot(i) + 1) as i16),
                Value::Null
            ))
        || table.unique_indexes.iter().any(|idx| {
            if bool_text {
                idx.columns.contains(&i)
                    || idx.include.contains(&i)
                    || idx
                        .concat_keys
                        .as_deref()
                        .is_some_and(|keys| keys.iter().any(|(_, right, _)| *right == i))
            } else {
                !idx.matches_key(&idx.columns)
            }
        })
        || !table.defaults.is_empty()
        || (!tree && !table.parents.is_empty())
        || !table.triggers.is_empty()
        || table.index_names().count()
            != table.gist_indexes.len()
                + table.unique_indexes.len()
                + usize::from(table.primary_key.is_some())
        || (!tree && (catalog.partitioned(key) || catalog.has_children(key)))
        || tree && (!table.gist_indexes.is_empty() || !table.rules.is_empty())
        || catalog.materialized(key)
        || catalog.relation_comments.contains_key(&oid)
        || catalog
            .sequence_owners
            .values()
            .any(|owner| owner.table == key)
        || catalog
            .tables
            .values()
            .any(|t| t.foreign_keys.iter().any(|fk| fk.parent == oid))
    {
        return Err(SqlError::new(
            "0A000",
            "cannot rewrite columns with these dependencies",
        ));
    }
    let t = staged.tables.get_mut(key).unwrap();
    if let Some((ty, ref using)) = target {
        let source = t.columns[i].ty;
        let widening = matches!(
            (source, ty),
            (Type::Int2, Type::Int4 | Type::Int8) | (Type::Int4, Type::Int8)
        );
        if bool_text {
            if !t.rules.is_empty()
                || !t.gist_indexes.is_empty()
                || !t.checks.is_empty()
                || !t.foreign_keys.is_empty()
                || catalog.statistics.values().any(|s| s.table == oid)
            {
                return Err(SqlError::new(
                    "0A000",
                    "cannot convert Boolean column with dependent objects",
                ));
            }
            t.rows = t
                .rows
                .iter()
                .cloned()
                .map(|mut row| {
                    if let Value::Bool(value) = row[i] {
                        row[i] = Value::Text(value.to_string());
                    }
                    row
                })
                .collect::<Vec<_>>()
                .into();
            staged.column_catalogs = Default::default();
        } else if using.is_some() || !widening {
            if !t.rows.is_empty() || t.index_names().next().is_some() || !t.rules.is_empty() {
                return Err(SqlError::new(
                    "0A000",
                    "column conversion requires an empty table without indexes or rules",
                ));
            }
            // Bind against the old column layout. An empty heap has no tuples
            // on which to evaluate the conversion or its domain constraints.
            let registry = catalog.enum_types();
            match (ty, using) {
                (Type::Text, None) if source == Type::Bytea => {}
                (Type::Varchar(_), None)
                    if matches!(source, Type::Int2 | Type::Int4 | Type::Int8) => {}
                (Type::Int4, Some(expr)) if matches!(source, Type::Varchar(_)) => {
                    let bound = bind::bind(expr, &t.columns)?;
                    if bound.ty != Type::Int4 {
                        return Err(SqlError::new(
                            "42804",
                            "USING expression must yield integer",
                        ));
                    }
                }
                (Type::Int4Range, Some(expr)) => {
                    let bound = bind::bind_with_context(
                        expr,
                        &t.columns,
                        BindingContext {
                            enums: Some(registry),
                            ..Default::default()
                        },
                    )?;
                    if bound.ty != ty {
                        return Err(SqlError::new(
                            "42804",
                            "USING expression must yield int4range",
                        ));
                    }
                }
                (Type::Domain(domain), None)
                    if registry.domain(domain.oid() as u32) == Some(domain)
                        && source.domain_base() == domain.base() => {}
                _ => return Err(SqlError::new("0A000", "unsupported column conversion")),
            }
        }
        t.columns[i].ty = ty;
        if let Some((_, id)) = catalog.enum_types().base.row_types.get(key) {
            // A routine signature keeps its row type OID. Rebind SQL bodies
            // against the same new descriptor as the table on the next call.
            staged
                .enums
                .as_mut()
                .unwrap()
                .base
                .composites
                .get_mut(id)
                .ok_or_else(|| limit("missing table row descriptor"))?[i]
                .1 = ty;
            staged.routines.invalidate();
            staged.column_catalogs = Default::default();
            staged.class_catalog.take();
            staged.enum_type_catalog.take();
        }
    } else {
        if t.columns.len() == 1 {
            return Err(SqlError::new("0A000", "zero-column tables are unsupported"));
        }
        for idx in &t.gist_indexes {
            if idx.column == i || idx.additional.contains(&i) || idx.include.contains(&i) {
                catalog.require_no_view_dependents(&idx.name)?;
                let oid = staged
                    .relation_oids
                    .remove(&idx.name)
                    .ok_or_else(|| limit("missing index identity"))?;
                staged.relation_comments.remove(&oid);
                staged.relation_estimates.remove(&oid);
                staged.index_nodes.remove(&oid);
            }
        }
        t.gist_indexes.retain(|idx| {
            idx.column != i && !idx.additional.contains(&i) && !idx.include.contains(&i)
        });
        for idx in &mut t.gist_indexes {
            idx.invalidate();
            for slot in std::iter::once(&mut idx.column)
                .chain(&mut idx.additional)
                .chain(&mut idx.include)
            {
                if *slot > i {
                    *slot -= 1;
                }
            }
        }
        let removed =
            |idx: &index::Definition| idx.columns.contains(&i) || idx.include.contains(&i);
        for idx in t.unique_indexes.iter().filter(|idx| removed(idx)) {
            catalog.require_no_view_dependents(&idx.name)?;
            staged.partitions.indexes.remove(&idx.name);
            let oid = staged
                .relation_oids
                .remove(&idx.name)
                .ok_or_else(|| limit("missing index identity"))?;
            staged.relation_comments.remove(&oid);
            staged.relation_estimates.remove(&oid);
            staged.index_nodes.remove(&oid);
        }
        t.unique_indexes.retain(|idx| !removed(idx));
        for idx in &mut t.unique_indexes {
            for slot in idx.columns.iter_mut().chain(&mut idx.include) {
                if *slot > i {
                    *slot -= 1;
                }
            }
        }
        if let Some(primary) = &mut t.primary_key {
            for slot in primary.columns.iter_mut().chain(&mut primary.include) {
                if *slot > i {
                    *slot -= 1;
                }
            }
        }
        let dropped = column_catalogs::dropped(catalog, table, i)?;
        let pos = t.dropped_slots.partition_point(|d| d.slot < dropped.slot);
        t.dropped_slots.insert(pos, dropped);
        let shift = |slot: usize| (slot != i).then(|| slot - usize::from(slot > i));
        t.not_null = t.not_null.iter().copied().filter_map(shift).collect();
        if let Some(names) = &mut t.not_null_names {
            *names = std::mem::take(names)
                .into_iter()
                .filter_map(|(slot, n)| shift(slot).map(|j| (j, n)))
                .collect();
        }
        t.columns.remove(i);
        t.rows = t
            .rows
            .iter()
            .cloned()
            .map(|mut row| {
                row.remove(i);
                row
            })
            .collect::<Vec<_>>()
            .into();
    }
    if let Some(opts) = &mut t.options {
        opts.base_modifiers = std::mem::take(&mut opts.base_modifiers)
            .into_iter()
            .filter(|(slot, _)| *slot != i)
            .map(|(slot, m)| (slot - usize::from(target.is_none() && slot > i), m))
            .collect();
        opts.external.retain(|&slot| slot != i);
        opts.plain.retain(|&slot| slot != i);
        opts.main_slots.retain(|&slot| slot != i);
        opts.pglz.retain(|&slot| slot != i);
        if target.is_none() {
            for slot in opts
                .external
                .iter_mut()
                .chain(&mut opts.plain)
                .chain(&mut opts.main_slots)
                .chain(&mut opts.pglz)
            {
                if *slot > i {
                    *slot -= 1;
                }
            }
        }
    }
    t.heap = None;
    t.null_counts = None;
    t.attribute_stats.retain(|s| s.column != i);
    if target.is_none() {
        for s in &mut t.attribute_stats {
            if s.column > i {
                s.column -= 1;
            }
        }
    }
    t.rebuild_indexes()?;
    staged.ensure_toast(key)?;
    staged.refresh_constraints(key)?;
    Ok(())
}
