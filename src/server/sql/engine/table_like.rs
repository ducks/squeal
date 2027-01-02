use super::*;
use crate::sql::parser::StorageStrategy;
use crate::sql::{
    SearchPath,
    parser::{ColumnDefinition, LikeClause},
};

struct SourceDescriptor<'a> {
    table: Option<&'a Table>,
    columns: std::borrow::Cow<'a, [Column]>,
}
fn source<'a>(
    catalog: &'a Catalog,
    clause: &LikeClause,
    path: SearchPath,
) -> Result<SourceDescriptor<'a>> {
    let name = &clause.source;
    require_writable_with_path(name, path, "relation").map_err(|e| e.at(clause.position))?;
    if let Some(view) = catalog.views.get(&name.name) {
        return Ok(SourceDescriptor {
            table: None,
            columns: view_query::StoredQuery::decode(view.as_bytes())?
                .columns()
                .to_vec()
                .into(),
        });
    }
    if catalog.sequences.contains_key(&name.name) {
        return Err(SqlError::new(
            "42809",
            format!("relation \"{name}\" is invalid in LIKE clause"),
        )
        .detail("This operation is not supported for sequences.")
        .at(clause.position));
    }
    let registry = catalog.enum_types();
    if !catalog.tables.contains_key(&name.name)
        && let Some(fields) = registry
            .resolve(None, &name.name)
            .and_then(|id| registry.base.composites.get(&id))
    {
        return Ok(SourceDescriptor {
            table: None,
            columns: fields
                .iter()
                .map(|(field, ty)| Column {
                    qualifier: None,
                    name: field.clone(),
                    ty: *ty,
                })
                .collect::<Vec<_>>()
                .into(),
        });
    }
    if catalog.relation_oids.contains_key(&name.name) && !catalog.tables.contains_key(&name.name) {
        return Err(SqlError::new(
            "42809",
            format!("relation \"{name}\" is invalid in LIKE clause"),
        )
        .at(clause.position));
    }
    let table = table_with_path(catalog, name, path).map_err(|e| e.at(clause.position))?;
    Ok(SourceDescriptor {
        table: Some(table),
        columns: table.columns.as_slice().into(),
    })
}

pub(super) struct Policies<'a> {
    pub(super) local_not_null: &'a mut Vec<String>,
    pub(super) compression: &'a mut Vec<(String, String)>,
    pub(super) storage: &'a mut Vec<(String, crate::sql::parser::StorageStrategy)>,
}

pub(super) fn columns(
    catalog: &Catalog,
    local: Vec<ColumnDefinition>,
    clauses: Vec<LikeClause>,
    checks: &mut Vec<crate::sql::parser::CheckDefinition>,
    defaults: &mut BTreeMap<String, defaults::StoredDefault>,
    policies: Policies<'_>,
    path: SearchPath,
) -> Result<Vec<ColumnDefinition>> {
    if clauses.is_empty() {
        return Ok(local);
    }
    let mut columns = Vec::new();
    let mut local = local.into_iter();
    let mut copied = BTreeSet::new();
    let mut position = 0;
    for clause in clauses {
        columns.extend(local.by_ref().take(clause.after - position));
        position = clause.after;
        let descriptor = source(catalog, &clause, path)?;
        if columns.len() + descriptor.columns.len() + local.len() > MAX_COLUMNS {
            return Err(limit("catalog capacity exceeded"));
        }
        for (index, column) in descriptor.columns.iter().enumerate() {
            if !copied.insert(column.name.clone()) {
                return Err(SqlError::new(
                    "42701",
                    format!("column \"{}\" specified more than once", column.name),
                ));
            }
            let Some(table) = descriptor.table else {
                columns.push((column.name.clone(), column.ty, None, None));
                continue;
            };
            let required = table.not_null.contains(&index).then(|| {
                table
                    .not_null_names
                    .as_ref()
                    .and_then(|names| names.get(&index).cloned())
            });
            if required.is_some() && !table.inherited_requirement(index) {
                policies.local_not_null.push(column.name.clone());
            }
            if clause.storage && toast::compressible(column.ty) {
                let strategy = column_strategy(table, index);
                policies.storage.push((column.name.clone(), strategy));
            }
            if clause.compression
                && table
                    .options
                    .as_ref()
                    .is_some_and(|opts| opts.pglz.contains(&index))
            {
                policies
                    .compression
                    .push((column.name.clone(), "pglz".to_owned()));
            }
            columns.push((column.name.clone(), column.ty, required, None));
            if let Some(default) = table.defaults.get(&index) {
                let copy = match &default.generation {
                    Some(mode) => !mode.identity() && clause.generated,
                    None => clause.defaults,
                };
                if copy {
                    // Preserve resolved sequence references. CREATE allocates a new default OID.
                    let mut copy = default.clone();
                    copy.oid = None;
                    defaults.insert(column.name.clone(), copy);
                }
            }
        }
        if clause.constraints
            && let Some(table) = descriptor.table
        {
            checks.extend(table.checks.iter().map(|(name, sql)| {
                crate::sql::parser::CheckDefinition {
                    name: Some(name.clone()),
                    sql: sql.clone(),
                    unenforced: table.constraint_oids[name].unenforced,
                    no_inherit: table.constraint_oids[name].no_inherit,
                }
            }));
        }
    }
    columns.extend(local);
    Ok(columns)
}

// These objects need the new relation identity and final column ordinals.
pub(super) struct Extras {
    pub(super) steps: Vec<Statement>,
    pub(super) index_comments: BTreeMap<usize, String>,
}
pub(super) fn extras(
    catalog: &Catalog,
    target: &RelationName,
    options: &mut crate::sql::parser::CreateOptions,
    path: SearchPath,
) -> Result<Extras> {
    let mut index_comments = BTreeMap::new();
    let mut steps = Vec::new();
    let mut sources = BTreeSet::new();
    for clause in &mut options.like {
        let descriptor = source(catalog, clause, path)?;
        if !sources.insert(&clause.source.name) {
            // Repeated columns are diagnosed when definitions are merged.
            clause.indexes = false;
            clause.comments = false;
            clause.statistics = false;
            clause.identity = false;
            continue;
        }
        if std::mem::take(&mut clause.statistics)
            && let Some(table) = descriptor.table
        {
            catalog.copy_statistics(
                &clause.source.name,
                table,
                target,
                clause.comments,
                &mut steps,
            )?;
        }
        if std::mem::take(&mut clause.identity)
            && let Some(table) = descriptor.table
        {
            for (&i, default) in &table.defaults {
                if let Some(mode) = default.generation.as_ref().filter(|g| g.identity()) {
                    let column = &table.columns[i];
                    let (_, sequence, _) = default
                        .sequence_id()
                        .and_then(|id| catalog.sequence(id))
                        .ok_or_else(|| limit("identity sequence missing"))?;
                    options
                        .serial
                        .push((column.name.clone(), sequence.options()));
                    options.generated.insert(column.name.clone(), mode.clone());
                }
            }
        }
        if std::mem::take(&mut clause.indexes)
            && let Some(table) = descriptor.table
        {
            if !table.gist_indexes.is_empty()
                || !table.brin_indexes.is_empty()
                || !table.gin_indexes.is_empty()
            {
                return Err(SqlError::new(
                    "0A000",
                    "LIKE INCLUDING INDEXES supports B-tree indexes only",
                ));
            }
            let mut copy_comment = |step: usize, name: &str| {
                if clause.comments
                    && let Some(text) = catalog
                        .relation_oids
                        .get(name)
                        .and_then(|oid| catalog.relation_comments.get(oid))
                        .and_then(|comments| comments.get(&0))
                {
                    index_comments.insert(step, text.clone());
                }
            };
            for idx in &table.unique_indexes {
                copy_comment(steps.len(), &idx.name);
                if idx.invalid || idx.nulls_not_distinct && idx.constraint.is_some() {
                    return Err(SqlError::new("0A000", "unsupported LIKE index options"));
                }
                if let Some(kind) = idx.constraint {
                    let names = |slots: &[usize]| {
                        slots
                            .iter()
                            .map(|&i| table.columns[i].name.clone())
                            .collect()
                    };
                    steps.push(Statement::AddKey(
                        target.clone(),
                        Box::new(crate::sql::parser::TableKey {
                            name: None,
                            primary: false,
                            exclusion: kind == table_key::Kind::Exclusion,
                            deferrable: table.deferrable(&idx.name),
                            columns: names(&idx.columns),
                            include: names(&idx.include),
                            using_index: None,
                            drop_constraint: None,
                            position: None,
                        }),
                    ));
                } else {
                    steps.push(copy_index(catalog, &idx.name, target, path)?);
                }
            }
            for idx in &table.ordered_indexes {
                copy_comment(steps.len(), &idx.name);
                steps.push(copy_index(catalog, &idx.name, target, path)?);
            }
            if let Some(pk) = &table.primary_key {
                copy_comment(steps.len(), &pk.name);
                if pk.deferred {
                    return Err(SqlError::new(
                        "0A000",
                        "copying deferred primary keys is unsupported",
                    ));
                }
                let columns = pk
                    .columns
                    .iter()
                    .map(|&i| table.columns[i].name.clone())
                    .collect();
                steps.push(Statement::AddPrimaryKey(
                    target.clone(),
                    None,
                    columns,
                    false,
                ));
            }
        }
        if std::mem::take(&mut clause.comments) {
            if let Some(table) = descriptor.table {
                for (name, id) in &table.constraint_oids {
                    let required = table
                        .not_null_names
                        .as_ref()
                        .is_some_and(|m| m.values().any(|n| n == name));
                    if (required || clause.constraints && table.checks.contains_key(name))
                        && let Some(text) = &id.comment
                    {
                        steps.push(Statement::CommentConstraint(
                            target.clone(),
                            name.clone(),
                            Some(text.clone()),
                        ));
                    }
                }
            }
            let Some(&oid) = catalog.relation_oids.get(&clause.source.name) else {
                continue;
            };
            if let Some(comments) = catalog.relation_comments.get(&oid) {
                for (&number, text) in comments.range(1..) {
                    let column = descriptor
                        .columns
                        .iter()
                        .enumerate()
                        .find(|(i, _)| {
                            descriptor.table.map_or(*i, |table| table.physical_slot(*i)) + 1
                                == number as usize
                        })
                        .ok_or_else(|| limit("missing commented column"))?
                        .1
                        .name
                        .clone();
                    steps.push(Statement::CommentRelation(
                        target.clone(),
                        Some(column),
                        Some(text.clone()),
                    ));
                }
            }
        }
    }
    Ok(Extras {
        steps,
        index_comments,
    })
}

fn column_strategy(table: &Table, index: usize) -> StorageStrategy {
    if table.main_storage(index) {
        StorageStrategy::Main
    } else if table.external(index) {
        StorageStrategy::External
    } else if table.plain(index) {
        StorageStrategy::Plain
    } else {
        StorageStrategy::Extended
    }
}

pub(super) fn inherit_storage(
    catalog: &Catalog,
    parents: &[String],
    local: &mut Vec<(String, StorageStrategy)>,
) -> Result<()> {
    let label = |s: &StorageStrategy| match s {
        StorageStrategy::Main => "MAIN",
        StorageStrategy::External => "EXTERNAL",
        StorageStrategy::Plain => "PLAIN",
        StorageStrategy::Extended => "EXTENDED",
        StorageStrategy::Compression(..) => unreachable!(),
    };
    let conflict =
        |name: &str, source: &StorageStrategy, target: &StorageStrategy, inherited: bool| {
            let prefix = if inherited { "inherited " } else { "" };
            SqlError::new(
                "42804",
                format!("{prefix}column \"{name}\" has a storage parameter conflict"),
            )
            .detail(format!("{} versus {}", label(source), label(target)))
        };
    let mut policies = BTreeMap::new();
    for parent in parents {
        let table = &catalog.tables[parent];
        for (index, column) in table.columns.iter().enumerate() {
            if !toast::compressible(column.ty) {
                continue;
            }
            let policy = column_strategy(table, index);
            if let Some(previous) = policies.get(&column.name)
                && label(previous) != label(&policy)
            {
                return Err(conflict(&column.name, previous, &policy, true));
            }
            policies.insert(column.name.clone(), policy);
        }
    }
    for (name, local_policy) in local.iter() {
        if let Some(policy) = policies.remove(name)
            && label(&policy) != label(local_policy)
        {
            return Err(conflict(name, &policy, local_policy, false));
        }
    }
    local.extend(policies);
    Ok(())
}

// Rebind expressions and predicates against the final physical column layout.
// Only accept one catalog-generated CREATE INDEX with known index identity.
fn copy_index(
    catalog: &Catalog,
    name: &str,
    target: &RelationName,
    path: SearchPath,
) -> Result<Statement> {
    let oid = catalog.relation_oids[name];
    let definitions = catalog.index_definitions();
    let definition = definitions
        .entries
        .get(&oid)
        .ok_or_else(|| limit("missing LIKE index definition"))?;
    let Statement::CreateIndex(Some(original), _, columns, kind, false, false) =
        crate::sql::parser::parse_with_path(&definition.sql, Some(catalog.enum_types()), path)?
    else {
        return Err(SqlError::new("0A000", "unsupported LIKE index definition"));
    };
    if original != name {
        return Err(limit("mismatched LIKE index definition"));
    }
    Ok(Statement::CreateIndex(
        None,
        target.clone(),
        columns,
        kind,
        false,
        false,
    ))
}
