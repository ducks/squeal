use super::*;
use std::sync::OnceLock;

#[derive(Clone, Default)]
pub(super) struct ColumnCatalogs {
    spaces: OnceLock<Result<Box<Table>>>,
    initial: OnceLock<Result<Box<Table>>>,
    authid: OnceLock<Result<Box<Table>>>,
    stats: OnceLock<Result<Box<Table>>>,
    opclass: OnceLock<Result<Box<Table>>>,
    opfamily: OnceLock<Result<Box<Table>>>,
    amproc: OnceLock<Result<Box<Table>>>,
    amop: OnceLock<Result<Box<Table>>>,
    attributes: OnceLock<Result<Box<Table>>>,
    inherits: OnceLock<Result<Box<Table>>>,
    indexes: OnceLock<Result<Box<Table>>>,
    pub(super) definitions: OnceLock<std::sync::Arc<super::super::regclass::IndexDefinitions>>,
    defaults: OnceLock<Result<Box<Table>>>,
}

impl ColumnCatalogs {
    pub(super) fn get<'a>(&'a self, name: &str, catalog: &Catalog) -> Option<Result<&'a Table>> {
        let entry = match name {
            "pg_init_privs" => self
                .initial
                .get_or_init(|| Ok(Box::new(catalog.namespaces.acls.initial()))),
            "pg_authid" => self
                .authid
                .get_or_init(|| Ok(Box::new(catalog.namespaces.acls.authid()))),
            "pg_tablespace" => self.spaces.get_or_init(|| {
                Ok(Box::new(relation(
                    "pg_tablespace",
                    &[("oid", Type::Oid), ("spcname", Type::Name)],
                    catalog.spaces.rows(),
                )))
            }),
            "pg_stats" => self.stats.get_or_init(|| stats(catalog).map(Box::new)),
            "pg_amop" => self
                .amop
                .get_or_init(|| Ok(Box::new(hash_class::table(catalog, name)))),
            "pg_amproc" => self
                .amproc
                .get_or_init(|| Ok(Box::new(hash_class::table(catalog, name)))),
            "pg_opfamily" => self
                .opfamily
                .get_or_init(|| Ok(Box::new(hash_class::table(catalog, name)))),
            "pg_opclass" => self
                .opclass
                .get_or_init(|| Ok(Box::new(hash_class::table(catalog, name)))),
            "pg_attribute" => self
                .attributes
                .get_or_init(|| attributes(catalog).map(Box::new)),
            "pg_inherits" => self
                .inherits
                .get_or_init(|| inherits(catalog).map(Box::new)),
            "pg_index" => self.indexes.get_or_init(|| indexes(catalog).map(Box::new)),
            "pg_attrdef" => self
                .defaults
                .get_or_init(|| defaults(catalog).map(Box::new)),
            _ => return None,
        };
        Some(entry.as_deref().map_err(Clone::clone))
    }

    pub(super) fn retain(&mut self, name: &str, table: &Table) {
        let slot = match name {
            "pg_tablespace" => &mut self.spaces,
            "pg_authid" => &mut self.authid,
            "pg_init_privs" => &mut self.initial,
            "pg_stats" => &mut self.stats,
            "pg_amop" => &mut self.amop,
            "pg_amproc" => &mut self.amproc,
            "pg_opfamily" => &mut self.opfamily,
            "pg_opclass" => &mut self.opclass,
            "pg_attribute" => &mut self.attributes,
            "pg_attrdef" => &mut self.defaults,
            "pg_index" => &mut self.indexes,
            "pg_inherits" => &mut self.inherits,
            _ => unreachable!(),
        };
        *slot = OnceLock::from(Ok(Box::new(table.clone())));
    }
}

pub(super) fn relation(name: &str, fields: &[(&str, Type)], rows: Vec<Vec<Value>>) -> Table {
    Table {
        tablespace: None,
        estimated_rows: None,
        null_counts: None,
        primary_key: None,
        parents: Vec::new(),
        foreign_keys: Vec::new(),
        triggers: Vec::new(),
        unique_indexes: Vec::new(),
        ordered_indexes: Vec::new(),
        brin_indexes: Vec::new(),
        gin_indexes: Vec::new(),
        checks: Default::default(),
        not_null: Default::default(),
        not_null_format: Some(1),
        not_null_names: Some(Default::default()),
        defaults: Default::default(),
        columns: fields
            .iter()
            .map(|(field, ty)| Column {
                qualifier: Some(name.into()),
                name: (*field).into(),
                ty: *ty,
            })
            .collect(),
        rows: rows.into(),
    }
}

fn append(rows: &mut Vec<Vec<Value>>, bytes: &mut usize, row: Vec<Value>) -> Result<()> {
    *bytes += row.iter().map(Value::bytes).sum::<usize>();
    if rows.len() >= MAX_ROWS || *bytes > MAX_BYTES {
        return Err(limit("column catalog exceeds scan budget"));
    }
    rows.push(row);
    Ok(())
}

fn stats(catalog: &Catalog) -> Result<Table> {
    let mut rows = Vec::new();
    let mut bytes = 0;
    for (name, table) in &catalog.tables {
        let Some((sample, counts)) = &table.null_counts else {
            continue;
        };
        for (column, count) in table.columns.iter().zip(counts) {
            append(
                &mut rows,
                &mut bytes,
                vec![
                    Value::Text("public".into()),
                    Value::Text(name.clone()),
                    Value::Text(column.name.clone()),
                    Value::Bool(false),
                    Value::Float4(super::super::float4::Float4::new(
                        *count as f32 / *sample as f32,
                    )),
                ],
            )?;
        }
    }
    Ok(relation(
        "pg_stats",
        &[
            ("schemaname", Type::Name),
            ("tablename", Type::Name),
            ("attname", Type::Name),
            ("inherited", Type::Bool),
            ("null_frac", Type::Float4),
        ],
        rows,
    ))
}

fn attributes(catalog: &Catalog) -> Result<Table> {
    let mut rows = Vec::new();
    let mut bytes = 0;
    let builtin = ["pg_proc", "pg_authid"].map(|name| {
        (
            name,
            super::super::regclass::catalog_oid(name).expect("registered system relation"),
        )
    });
    for (name, oid) in builtin.into_iter().chain(
        catalog
            .relation_oids
            .iter()
            .map(|(name, oid)| (name.as_str(), *oid)),
    ) {
        let table = if super::super::regclass::catalog_oid(name).is_some() {
            Some(super::table(
                catalog,
                &RelationName::new(None, name.into()),
            )?)
        } else {
            catalog.tables.get(name)
        };
        let view;
        let columns = if let Some(t) = table {
            t.columns.as_slice()
        } else if let Some(definition) = catalog.views.get(name) {
            view = view_query::StoredQuery::decode(definition.as_bytes())?;
            view.columns()
        } else {
            continue;
        };
        for (i, column) in columns.iter().enumerate() {
            let ty = column.ty;
            let number = privileges::attribute_number(name, &column.name, i)?;
            let required = table.is_some_and(|t| t.not_null.contains(&i));
            let default = table
                .and_then(|t| t.defaults.get(&i))
                .is_some_and(|d| !d.is_null_constant());
            append(
                &mut rows,
                &mut bytes,
                vec![
                    Value::Integer(oid.into()),
                    Value::Text(column.name.clone()),
                    Value::Integer(ty.oid().into()),
                    Value::Integer(ty.size().into()),
                    Value::Integer(number.into()),
                    Value::Integer(i64::from(matches!(ty, Type::Array(_)))),
                    Value::Integer(ty.typmod().into()),
                    Value::Bool(required),
                    Value::Bool(default),
                    Value::Byte(0),
                    Value::Byte(0),
                    Value::Bool(false),
                    Value::Integer(system_catalogs::collation(ty).into()),
                    catalog.namespaces.acls.column(oid, number),
                ],
            )?;
        }
    }
    Ok(relation(
        "pg_attribute",
        &[
            ("attrelid", Type::Oid),
            ("attname", Type::Name),
            ("atttypid", Type::Oid),
            ("attlen", Type::Int2),
            ("attnum", Type::Int2),
            ("attndims", Type::Int2),
            ("atttypmod", Type::Int4),
            ("attnotnull", Type::Bool),
            ("atthasdef", Type::Bool),
            ("attidentity", Type::Char),
            ("attgenerated", Type::Char),
            ("attisdropped", Type::Bool),
            ("attcollation", Type::Oid),
            ("attacl", Type::AclArray),
        ],
        rows,
    ))
}

fn defaults(catalog: &Catalog) -> Result<Table> {
    let mut rows = Vec::new();
    let mut bytes = 0;
    for (name, table) in &catalog.tables {
        let oid = catalog
            .relation_oids
            .get(name)
            .ok_or_else(|| limit("missing table identity"))?;
        for (&i, default) in &table.defaults {
            if default.is_null_constant() {
                continue;
            }
            let sql = default.expression(catalog, table.columns[i].ty)?;
            append(
                &mut rows,
                &mut bytes,
                vec![
                    Value::Integer((*oid).into()),
                    Value::Integer((i + 1) as i64),
                    Value::Text(sql),
                ],
            )?;
        }
    }
    Ok(relation(
        "pg_attrdef",
        &[
            ("adrelid", Type::Oid),
            ("adnum", Type::Int2),
            ("adbin", Type::PgNodeTree),
        ],
        rows,
    ))
}

fn indexes(catalog: &Catalog) -> Result<Table> {
    use super::super::discovery::Kind::Int2Vector;
    let mut rows = Vec::new();
    let mut bytes = 0;
    for (name, table) in &catalog.tables {
        let oid = catalog
            .relation_oids
            .get(name)
            .ok_or_else(|| limit("missing table identity"))?;
        let mut add = |index: &str,
                       attributes: &[usize],
                       keys: usize,
                       unique: bool,
                       primary: bool,
                       nulls_not_distinct: bool| {
            let index_oid = catalog
                .relation_oids
                .get(index)
                .ok_or_else(|| limit("missing index identity"))?;
            let vector = attributes
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            append(
                &mut rows,
                &mut bytes,
                vec![
                    Value::Integer((*index_oid).into()),
                    Value::Integer((*oid).into()),
                    Value::Integer(attributes.len() as i64),
                    Value::Integer(keys as i64),
                    Value::Bool(unique),
                    Value::Bool(nulls_not_distinct),
                    Value::Bool(primary),
                    Value::Bool(
                        !primary || !table.primary_key.as_ref().is_some_and(|key| key.deferred),
                    ),
                    Value::Bool(true),
                    Value::Bool(true),
                    Value::Bool(true),
                    Value::Scalar(Int2Vector, vector),
                ],
            )
        };
        if let Some(key) = &table.primary_key {
            let columns: Vec<_> = key.columns.iter().map(|column| column + 1).collect();
            add(&key.name, &columns, columns.len(), true, true, false)?;
        }
        for index in &table.unique_indexes {
            add(
                &index.name,
                &index.attributes(),
                index.columns.len(),
                true,
                false,
                index.nulls_not_distinct,
            )?;
        }
        for index in &table.ordered_indexes {
            let (keys, columns) = index.attributes(table.columns.len());
            add(&index.name, &columns, keys, false, false, false)?;
        }
        for index in &table.brin_indexes {
            add(&index.name, &[index.column + 1], 1, false, false, false)?;
        }
        for index in &table.gin_indexes {
            add(&index.name, &[index.column + 1], 1, false, false, false)?;
        }
    }
    Ok(relation(
        "pg_index",
        &[
            ("indexrelid", Type::Oid),
            ("indrelid", Type::Oid),
            ("indnatts", Type::Int2),
            ("indnkeyatts", Type::Int2),
            ("indisunique", Type::Bool),
            ("indnullsnotdistinct", Type::Bool),
            ("indisprimary", Type::Bool),
            ("indimmediate", Type::Bool),
            ("indisvalid", Type::Bool),
            ("indisready", Type::Bool),
            ("indislive", Type::Bool),
            ("indkey", Type::Scalar(Int2Vector)),
        ],
        rows,
    ))
}

fn inherits(catalog: &Catalog) -> Result<Table> {
    let mut rows = Vec::new();
    let mut bytes = 0;
    for (child, table) in &catalog.tables {
        for (i, parent) in table.parents.iter().enumerate() {
            let oid = |name: &str| {
                catalog
                    .relation_oids
                    .get(name)
                    .map(|&n| Value::Integer(n.into()))
                    .ok_or_else(|| limit("missing inheritance relation"))
            };
            append(
                &mut rows,
                &mut bytes,
                vec![
                    oid(child)?,
                    oid(parent)?,
                    Value::Integer((i + 1) as i64),
                    Value::Bool(false),
                ],
            )?;
        }
    }
    Ok(relation(
        "pg_inherits",
        &[
            ("inhrelid", Type::Oid),
            ("inhparent", Type::Oid),
            ("inhseqno", Type::Int4),
            ("inhdetachpending", Type::Bool),
        ],
        rows,
    ))
}
