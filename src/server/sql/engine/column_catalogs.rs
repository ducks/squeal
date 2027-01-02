use super::*;
use std::sync::OnceLock;

// A portal carries a slot for every catalog. Keep diagnostics out of empty slots.
type CachedResult = std::result::Result<Box<Table>, Box<SqlError>>;
#[derive(Clone, Default)]
struct CachedTable(OnceLock<CachedResult>);
impl CachedTable {
    fn get_or_init(&self, make: impl FnOnce() -> Result<Box<Table>>) -> &CachedResult {
        self.0.get_or_init(|| make().map_err(Box::new))
    }
}
impl From<Table> for CachedTable {
    fn from(table: Table) -> Self {
        Self(OnceLock::from(Ok(Box::new(table))))
    }
}

#[derive(Clone, Default)]
pub(super) struct ColumnCatalogs {
    pub(super) snapshot_sizes: Option<crate::sql::regclass::StorageMap>,
    available: OnceLock<Box<[Table; 2]>>,
    spaces: CachedTable,
    methods: CachedTable,
    conversions: CachedTable,
    links: OnceLock<Box<[CachedTable; catalog_links::DYNAMIC.len()]>>,
    initial: CachedTable,
    roles: CachedTable,
    policy: CachedTable,
    rewrite: CachedTable,
    extended: CachedTable,
    casts: CachedTable,
    pg_shdepend: CachedTable,
    pg_largeobject: CachedTable,
    pg_largeobject_metadata: CachedTable,
    pg_replication_origin: CachedTable,
    depends: CachedTable,
    authid: CachedTable,
    stats: CachedTable,
    statistic: CachedTable,
    opclass: CachedTable,
    opfamily: CachedTable,
    operators: CachedTable,
    amproc: CachedTable,
    amop: CachedTable,
    attributes: CachedTable,
    inherits: CachedTable,
    indexes: CachedTable,
    index_view: CachedTable,
    constraints: CachedTable,
    locks: CachedTable,
    database: CachedTable,
    events: CachedTable,
    prepared: Option<Box<Table>>,
    cursors: Option<Box<Table>>,
    memory: Option<Box<Table>>,
    settings: Option<Box<Table>>,
    zones: Option<Box<Table>>,
    abbrevs: Option<Box<Table>>,
    copy_progress: CachedTable,
    wal: Option<Box<Table>>,
    slru: Option<Box<Table>>,
    pub(super) temporary_indexes: Option<std::sync::Arc<super::super::regclass::IndexDefinitions>>,
    pub(super) definitions: OnceLock<std::sync::Arc<super::super::regclass::IndexDefinitions>>,
    defaults: CachedTable,
}

pub(super) const LINK_CACHE_BYTES: usize =
    std::mem::size_of::<[CachedTable; catalog_links::DYNAMIC.len()]>();
impl ColumnCatalogs {
    pub(super) fn get<'a>(&'a self, name: &str, catalog: &Catalog) -> Option<Result<&'a Table>> {
        if let Some(i) = server_views::NAMES[..2].iter().position(|v| *v == name) {
            return Some(Ok(&self
                .available
                .get_or_init(|| Box::new(server_views::extensions(catalog)))[i]));
        }
        if let Some(i) = catalog_links::DYNAMIC.iter().position(|n| *n == name) {
            let entry = self.links.get_or_init(Default::default)[i]
                .get_or_init(|| catalog_links::table(catalog, name).map(Box::new));
            return Some(entry.as_deref().map_err(|e| (**e).clone()));
        }
        let entry = match name {
            "pg_am" if !catalog.methods.is_empty() || self.methods.0.get().is_some() => self
                .methods
                .get_or_init(|| Ok(Box::new(catalog.method_catalog()))),
            "pg_conversion" if !catalog.namespaces.conversions.is_empty() => self
                .conversions
                .get_or_init(|| Ok(Box::new(catalog.namespaces.conversion_table()))),
            "pg_init_privs" => self
                .initial
                .get_or_init(|| Ok(Box::new(catalog.namespaces.acls.initial()))),
            "pg_roles" => self
                .roles
                .get_or_init(|| Ok(Box::new(catalog.namespaces.acls.roles_view()))),
            // The server has no policy or extended statistics DDL. These
            // native catalogs expose their descriptors with no objects.
            "pg_rewrite" => self
                .rewrite
                .get_or_init(|| rules::catalog(catalog).map(Box::new)),
            "pg_policy" => self.policy.get_or_init(|| {
                Ok(Box::new(relation(
                    "pg_policy",
                    &[
                        ("oid", Type::Oid),
                        ("polname", Type::Name),
                        ("polrelid", Type::Oid),
                        ("polcmd", Type::Char),
                        ("polpermissive", Type::Bool),
                        ("polroles", Type::Array(crate::sql::array::Element::Oid)),
                        ("polqual", Type::PgNodeTree),
                        ("polwithcheck", Type::PgNodeTree),
                    ],
                    vec![],
                )))
            }),
            "pg_statistic_ext" => self.extended.get_or_init(|| {
                Ok(Box::new(relation(
                    "pg_statistic_ext",
                    &[
                        ("oid", Type::Oid),
                        ("stxrelid", Type::Oid),
                        ("stxname", Type::Name),
                        ("stxnamespace", Type::Oid),
                        ("stxowner", Type::Oid),
                        (
                            "stxkeys",
                            Type::Scalar(crate::sql::discovery::Kind::Int2Vector),
                        ),
                        ("stxstattarget", Type::Int2),
                        ("stxkind", Type::Array(crate::sql::array::Element::Char)),
                        ("stxexprs", Type::PgNodeTree),
                    ],
                    catalog.statistics_rows(),
                )))
            }),
            "pg_cast" => self
                .casts
                .get_or_init(|| Ok(Box::new(casts::table(catalog, name)))),
            "pg_shdepend" => self
                .pg_shdepend
                .get_or_init(|| Ok(Box::new(extra_catalog(catalog, name)))),
            "pg_largeobject" => self
                .pg_largeobject
                .get_or_init(|| Ok(Box::new(extra_catalog(catalog, name)))),
            "pg_largeobject_metadata" => self
                .pg_largeobject_metadata
                .get_or_init(|| Ok(Box::new(extra_catalog(catalog, name)))),
            "pg_replication_origin" => self
                .pg_replication_origin
                .get_or_init(|| Ok(Box::new(extra_catalog(catalog, name)))),
            "pg_depend" => self
                .depends
                .get_or_init(|| Ok(Box::new(casts::table(catalog, name)))),
            "pg_authid" => self
                .authid
                .get_or_init(|| Ok(Box::new(catalog.namespaces.acls.authid()))),
            "pg_tablespace" => self.spaces.get_or_init(|| {
                Ok(Box::new(relation(
                    "pg_tablespace",
                    &[
                        ("oid", Type::Oid),
                        ("spcname", Type::Name),
                        ("spcowner", Type::Oid),
                    ],
                    catalog
                        .spaces
                        .rows()
                        .into_iter()
                        .map(|mut row| {
                            row.push(Value::Integer(10));
                            row
                        })
                        .collect(),
                )))
            }),
            "pg_statistic" => self
                .statistic
                .get_or_init(|| attribute_stats::view(catalog, None, true).map(Box::new)),
            "pg_stats" => self
                .stats
                .get_or_init(|| attribute_stats::view(catalog, None, false).map(Box::new)),
            "pg_amop" => self
                .amop
                .get_or_init(|| Ok(Box::new(hash_class::table(catalog, name)))),
            "pg_operator" => self
                .operators
                .get_or_init(|| Ok(Box::new(comparison::table(catalog)))),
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
            "pg_locks" => {
                return self
                    .locks
                    .0
                    .get()
                    .map(|entry| entry.as_deref().map_err(|e| (**e).clone()));
            }
            "pg_timezone_names" => return self.zones.as_deref().map(Ok),
            "pg_timezone_abbrevs" => return self.abbrevs.as_deref().map(Ok),
            "pg_stat_progress_copy" => self
                .copy_progress
                .get_or_init(|| Ok(Box::new(triggers::progress_view(Vec::new())))),
            "pg_stat_wal" => return self.wal.as_deref().map(Ok),
            "pg_stat_slru" => return self.slru.as_deref().map(Ok),
            "pg_settings" => return self.settings.as_deref().map(Ok),
            "pg_backend_memory_contexts" => return self.memory.as_deref().map(Ok),
            "pg_cursors" => return self.cursors.as_deref().map(Ok),
            "pg_prepared_statements" => return self.prepared.as_deref().map(Ok),
            "pg_database" => self.database.get_or_init(|| {
                let mut rows = vec![vec![
                    Value::Integer(catalog.database_oid.into()),
                    Value::Text(catalog.database_name.clone()),
                    Value::Bool(false),
                    Value::Bool(true),
                    Value::Bool(catalog.login_flag()),
                ]];
                if catalog.database_name != "postgres" {
                    rows.push(vec![
                        Value::Integer(5),
                        Value::Text("postgres".into()),
                        Value::Bool(false),
                        Value::Bool(true),
                        Value::Bool(false),
                    ]);
                }
                for row in &mut rows {
                    row.extend([
                        Value::Integer(10),
                        Value::Integer(-1),
                        Value::Integer(1663),
                        Value::Null,
                    ]);
                }
                for (name, db) in &catalog.databases {
                    rows.push(vec![
                        Value::Integer(db.oid.into()),
                        Value::Text(name.clone()),
                        Value::Bool(false),
                        Value::Bool(false),
                        Value::Bool(false),
                        Value::Integer(db.owner.into()),
                        Value::Integer(db.connections.into()),
                        Value::Integer(db.space.unwrap_or(1663).into()),
                        db.acl.clone().map(Value::Text).unwrap_or(Value::Null),
                    ]);
                }
                Ok(Box::new(relation(
                    "pg_database",
                    &[
                        ("oid", Type::Oid),
                        ("datname", Type::Name),
                        ("datistemplate", Type::Bool),
                        ("datallowconn", Type::Bool),
                        ("dathasloginevt", Type::Bool),
                        ("datdba", Type::Oid),
                        ("datconnlimit", Type::Int4),
                        ("dattablespace", Type::Oid),
                        ("datacl", Type::AclArray),
                    ],
                    rows,
                )))
            }),
            "pg_event_trigger" => self
                .events
                .get_or_init(|| Ok(Box::new(catalog.events.table()))),
            "pg_constraint" => self
                .constraints
                .get_or_init(|| constraint_catalog::table(catalog).map(Box::new)),
            "pg_indexes" => self
                .index_view
                .get_or_init(|| index_view(catalog).map(Box::new)),
            "pg_index" => self.indexes.get_or_init(|| indexes(catalog).map(Box::new)),
            "pg_attrdef" => self
                .defaults
                .get_or_init(|| defaults(catalog).map(Box::new)),
            _ => return catalog_links::fixed(name).map(Ok),
        };
        Some(entry.as_deref().map_err(|e| (**e).clone()))
    }

    pub(super) fn retain(&mut self, name: &str, table: &Table) {
        if let Some(i) = catalog_links::DYNAMIC.iter().position(|n| *n == name) {
            self.links.get_or_init(Default::default);
            self.links.get_mut().unwrap()[i] = CachedTable::from(table.clone());
            return;
        }
        if catalog_links::fixed(name).is_some() {
            return;
        }
        let slot = match name {
            "pg_am" => &mut self.methods,
            "pg_stat_progress_copy" => &mut self.copy_progress,
            "pg_tablespace" => &mut self.spaces,
            "pg_roles" => &mut self.roles,
            "pg_rewrite" => &mut self.rewrite,
            "pg_policy" => &mut self.policy,
            "pg_statistic_ext" => &mut self.extended,
            "pg_cast" => &mut self.casts,
            "pg_shdepend" => &mut self.pg_shdepend,
            "pg_largeobject" => &mut self.pg_largeobject,
            "pg_largeobject_metadata" => &mut self.pg_largeobject_metadata,
            "pg_replication_origin" => &mut self.pg_replication_origin,
            "pg_depend" => &mut self.depends,
            "pg_authid" => &mut self.authid,
            "pg_init_privs" => &mut self.initial,
            "pg_statistic" => &mut self.statistic,
            "pg_stats" => &mut self.stats,
            "pg_amop" => &mut self.amop,
            "pg_operator" => &mut self.operators,
            "pg_amproc" => &mut self.amproc,
            "pg_opfamily" => &mut self.opfamily,
            "pg_opclass" => &mut self.opclass,
            "pg_attribute" => &mut self.attributes,
            "pg_attrdef" => &mut self.defaults,
            "pg_index" => &mut self.indexes,
            "pg_indexes" => &mut self.index_view,
            "pg_constraint" => &mut self.constraints,
            "pg_locks" => &mut self.locks,
            "pg_database" => &mut self.database,
            "pg_event_trigger" => &mut self.events,
            "pg_inherits" => &mut self.inherits,
            _ => unreachable!(),
        };
        *slot = CachedTable::from(table.clone());
    }
}

pub(super) fn relation(name: &str, fields: &[(&str, Type)], rows: Vec<Vec<Value>>) -> Table {
    Table {
        tablespace: None,
        heap: None,
        unlogged: false,
        autovacuum_disabled: false,
        options: None,
        estimated_rows: None,
        null_counts: None,
        attribute_stats: Vec::new(),
        primary_key: None,
        parents: Vec::new(),
        inherited_slots: Vec::new(),
        dropped_slots: Vec::new(),
        declared_local: Vec::new(),
        foreign_keys: Vec::new(),
        triggers: Vec::new(),
        rules: Vec::new(),
        unique_indexes: Vec::new(),
        ordered_indexes: Vec::new(),
        gist_indexes: Vec::new(),
        brin_indexes: Vec::new(),
        gin_indexes: Vec::new(),
        checks: Default::default(),
        not_null: Default::default(),
        constraint_oids: Default::default(),
        replica: None,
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

pub(super) fn append(rows: &mut Vec<Vec<Value>>, bytes: &mut usize, row: Vec<Value>) -> Result<()> {
    *bytes += row.iter().map(Value::bytes).sum::<usize>();
    if rows.len() >= MAX_ROWS || *bytes > MAX_BYTES {
        return Err(limit("column catalog exceeds scan budget"));
    }
    rows.push(row);
    Ok(())
}

impl ColumnCatalogs {
    pub(super) fn include_temp_stats(&mut self, public: &Catalog, local: &Catalog) {
        self.statistic = CachedTable(OnceLock::from(
            attribute_stats::view(public, Some(local), true)
                .map(Box::new)
                .map_err(Box::new),
        ));
        self.stats = CachedTable(OnceLock::from(
            attribute_stats::view(public, Some(local), false)
                .map(Box::new)
                .map_err(Box::new),
        ));
    }
    pub(super) fn invalidate_stats(&mut self) {
        self.stats = Default::default();
        self.statistic = Default::default();
    }
}

// Generated catalogs are read-only. Build the unique key over the actual
// projection before exposing it, including dynamically allocated objects.
pub(super) fn oid_key(table: &Table, index: &str) -> Result<primary_key::Definition> {
    let column = table
        .columns
        .iter()
        .position(|column| column.name == "oid" && column.ty == Type::Oid)
        .ok_or_else(|| limit("missing catalog OID key"))?;
    let key = primary_key::Definition {
        name: index.to_owned(),
        columns: vec![column],
        deferred: false,
        include: vec![],
    };
    let mut keys = primary_key::Keys::primary(&key, table)?;
    for row in &table.rows {
        if !matches!(row.get(column), Some(Value::Integer(1..=4294967295))) {
            return Err(limit("invalid catalog OID"));
        }
        keys.insert(row)?;
    }
    Ok(key)
}

pub(super) fn attribute_count(catalog: &Catalog, name: &str, oid: u32, kind: u8) -> i64 {
    use crate::sql::regclass::bootstrap::RELNATTS;
    if let Ok(index) = RELNATTS.binary_search_by_key(&oid, |row| row.0) {
        return RELNATTS[index].1;
    }
    match kind {
        b't' | b'S' => 3,
        b'f' => catalog
            .foreign
            .tables
            .get(name)
            .map_or(0, |def| def.columns.len() as i64),
        b'i' | b'I' => index_attribute::columns(catalog, name).map_or(0, |cols| cols.len() as i64),
        b'v' => catalog
            .views
            .get(name)
            .and_then(|v| view_query::StoredQuery::decode(v.as_bytes()).ok())
            .map_or(0, |v| v.columns().len() as i64),
        b'c' => catalog
            .enum_types()
            .definitions
            .iter()
            .find(|(_, d)| d.relation == Some(oid))
            .and_then(|(id, _)| catalog.enum_types().base.composites.get(id))
            .map_or(0, |cols| cols.len() as i64),
        _ => catalog
            .namespaces
            .scoped
            .values()
            .find(|e| e.oid == oid)
            .map(|e| &e.table)
            .or_else(|| catalog.tables.get(name))
            .map_or(0, |t| t.attribute_count() as i64),
    }
}

// These relation kinds have catalog identities but no ordinary Table.
fn auxiliary_columns(catalog: &Catalog) -> BTreeMap<u32, (u8, Vec<Column>)> {
    let mut extra = BTreeMap::new();
    let col = |name: &str, ty| Column {
        name: name.into(),
        ty,
        qualifier: None,
    };
    let builtin = crate::sql::regclass::bootstrap::TOAST
        .iter()
        .map(|&(_, oid)| oid);
    let user = catalog
        .tables
        .values()
        .filter_map(|t| t.options.as_ref()?.toast_oid);
    for oid in builtin.chain(user) {
        extra.insert(
            oid,
            (
                b't',
                vec![
                    col("chunk_id", Type::Oid),
                    col("chunk_seq", Type::Int4),
                    col("chunk_data", Type::Bytea),
                ],
            ),
        );
    }
    for index in catalog
        .tables
        .values()
        .filter_map(|t| t.options.as_ref()?.toast_index)
    {
        extra.insert(
            index,
            (
                b'i',
                vec![col("chunk_id", Type::Oid), col("chunk_seq", Type::Int4)],
            ),
        );
    }
    for name in catalog.sequences.keys() {
        if let Some(&oid) = catalog.relation_oids.get(name) {
            extra.insert(
                oid,
                (
                    b'S',
                    vec![
                        col("last_value", Type::Int8),
                        col("log_cnt", Type::Int8),
                        col("is_called", Type::Bool),
                    ],
                ),
            );
        }
    }
    for (id, def) in &catalog.enum_types().definitions {
        if let (Some(oid), Some(fields)) =
            (def.relation, catalog.enum_types().base.composites.get(id))
        {
            extra.insert(
                oid,
                (b'c', fields.iter().map(|(n, t)| col(n, *t)).collect()),
            );
        }
    }
    extra
}

type Layout = (i64, bool, u8, u8);
fn layouts(catalog: &Catalog) -> Result<BTreeMap<i64, Layout>> {
    use Value::{Bool as B, Byte as C, Integer as I};
    let types = super::table(catalog, &RelationName::new(None, "pg_type".into()))?;
    Ok(types
        .rows
        .iter()
        .filter_map(|r| match (&r[0], &r[12], &r[15], &r[16], &r[17]) {
            (I(oid), I(len), B(byval), C(align), C(storage)) => {
                Some((*oid, (*len, *byval, *align, *storage)))
            }
            _ => None,
        })
        .collect())
}
fn layout(layouts: &BTreeMap<i64, Layout>, ty: Type) -> Result<Layout> {
    layouts
        .get(&i64::from(ty.oid()))
        .copied()
        .or_else(|| {
            // Array wrappers can lack their own registered pg_type entry.
            // Their alignment follows the element's double-word requirement.
            let Type::Array(element) = ty else {
                return None;
            };
            let (_, _, align, _) = layouts.get(&i64::from(element.ty().oid()))?;
            Some((-1, false, if *align == b'd' { b'd' } else { b'i' }, b'x'))
        })
        .ok_or_else(|| {
            SqlError::new(
                "0A000",
                format!("unsupported attribute layout for {}", ty.name()),
            )
        })
}
pub(super) fn dropped(catalog: &Catalog, t: &Table, i: usize) -> Result<change_column::Dropped> {
    let ty = t.columns[i].ty;
    let (len, byval, align, storage) = layout(&layouts(catalog)?, ty)?;
    let storage = if t.plain(i) {
        b'p'
    } else if t.main_storage(i) {
        b'm'
    } else if t.external(i) {
        b'e'
    } else {
        storage
    };
    Ok(change_column::Dropped {
        slot: t.physical_slot(i),
        len,
        byval,
        align,
        storage,
        collation: system_catalogs::collation(ty),
    })
}

impl Catalog {
    pub(in crate::sql) fn include_temporary_attributes(&mut self, local: &Catalog) -> Result<()> {
        let mut public = attributes(self)?;
        let temporary = local
            .clone()
            .with_public_ranges(self, |local| attributes(local))?;
        let mut rows = public.rows.to_vec();
        let mut bytes = rows.iter().flatten().map(Value::bytes).sum();
        for row in temporary.rows.iter() {
            if matches!(row.first(),Some(Value::Integer(oid)) if *oid>=relation_identity::FIRST_USER_OID as i64)
            {
                append(&mut rows, &mut bytes, row.clone())?;
            }
        }
        public.rows = rows.into();
        self.column_catalogs.attributes = CachedTable(OnceLock::from(Ok(Box::new(public))));
        Ok(())
    }
}

fn attributes(catalog: &Catalog) -> Result<Table> {
    let mut rows = Vec::new();
    let mut bytes = 0;
    use Value::{Bool as B, Byte as C, Integer as I};
    for &(
        rel,
        name,
        ty,
        len,
        num,
        dims,
        modifier,
        required,
        default,
        coll,
        storage,
        byval,
        align,
    ) in crate::sql::regclass::bootstrap::ATTRIBUTES
    {
        append(
            &mut rows,
            &mut bytes,
            vec![
                I(rel),
                Value::Text(name.into()),
                I(ty),
                I(len),
                I(num),
                I(dims),
                I(modifier),
                B(required),
                B(default),
                C(0),
                C(0),
                B(false),
                I(coll),
                catalog.namespaces.acls.column(rel as u32, num as i16),
                C(storage),
                Value::Null,
                C(0),
                I(0),
                B(true),
                C(align),
                B(byval),
                Value::Null,
            ],
        )?;
    }
    let layouts = layouts(catalog)?;
    let extras = auxiliary_columns(catalog);
    for (name, oid) in catalog
        .relation_oids
        .iter()
        .map(|(name, oid)| (name.as_str(), *oid))
        .chain(
            catalog
                .namespaces
                .scoped
                .values()
                .map(|entry| (entry.name.as_str(), entry.oid)),
        )
        .chain(
            extras
                .iter()
                .filter(|(_, (kind, _))| *kind != b'S')
                .map(|(&id, _)| ("", id)),
        )
    {
        let table = if let Some(entry) = catalog.namespaces.scoped.values().find(|e| e.oid == oid) {
            Some(&entry.table)
        } else if super::super::regclass::catalog_oid(name).is_some() {
            Some(super::table(
                catalog,
                &RelationName::new(None, name.into()),
            )?)
        } else {
            catalog.descriptor(name)
        };
        let view;
        let index;
        let columns = if let Some((_, cols)) = extras.get(&oid) {
            cols.as_slice()
        } else if let Some(t) = table {
            t.columns.as_slice()
        } else if let Some(definition) = catalog.foreign.tables.get(name) {
            &definition.columns
        } else if let Some(definition) = catalog.views.get(name) {
            view = view_query::StoredQuery::decode(definition.as_bytes())?;
            view.columns()
        } else if let Some(attrs) = index_attribute::columns(catalog, name) {
            index = attrs;
            &index
        } else {
            continue;
        };
        let kind = extras.get(&oid).map(|(kind, _)| *kind);
        let stats = if table.is_none() && kind.is_none() {
            catalog.tables.values().find_map(|t| {
                t.ordered_indexes
                    .iter()
                    .find(|idx| idx.name.as_ref() == name)
                    .and_then(|idx| idx.statistics.as_ref())
                    .or_else(|| {
                        t.unique_indexes
                            .iter()
                            .find(|idx| idx.name == name)
                            .and_then(|idx| idx.statistics.as_ref())
                    })
            })
        } else {
            None
        };
        let dropped = table.map_or(&[][..], |t| t.dropped_slots.as_slice());
        let mut removed = 0;
        for slot in 0..columns.len() + dropped.len() {
            if let Some(d) = dropped.get(removed).filter(|d| d.slot == slot) {
                let num = (slot + 1) as i64;
                append(
                    &mut rows,
                    &mut bytes,
                    vec![
                        I(oid.into()),
                        Value::Text(format!("........pg.dropped.{num}........")),
                        I(0),
                        I(d.len),
                        I(num),
                        I(0),
                        I(-1),
                        B(false),
                        B(false),
                        C(0),
                        C(0),
                        B(true),
                        I(d.collation.into()),
                        Value::Null,
                        C(d.storage),
                        Value::Null,
                        C(0),
                        I(0),
                        B(true),
                        C(d.align),
                        B(d.byval),
                        Value::Null,
                    ],
                )?;
                removed += 1;
                continue;
            }
            let i = slot - removed;
            let column = &columns[i];
            let ty = column.ty;
            let (len, byval, align, storage) = layout(&layouts, ty)?;
            let inherited = table.map_or(0, |t| {
                t.parents
                    .iter()
                    .filter(|p| {
                        catalog.tables.get(*p).is_some_and(|parent| {
                            parent.columns.iter().any(|c| c.name == column.name)
                        })
                    })
                    .count()
            });
            let local =
                inherited == 0 || table.is_some_and(|t| t.declared_local.contains(&(i as u8)));
            let number = privileges::attribute_number(name, &column.name, slot)?;
            let required = matches!(kind, Some(b't' | b'S'))
                || (i == 0 && super::super::regclass::oid_index(name).is_some())
                || table.is_some_and(|t| t.not_null.contains(&i));
            let default = table
                .and_then(|t| t.defaults.get(&i))
                .is_some_and(|d| d.has_definition());
            let (identity, generated) = match table
                .and_then(|t| t.defaults.get(&i))
                .and_then(|d| d.generation.as_ref())
            {
                Some(Generation::Always) => (b'a', 0),
                Some(Generation::ByDefault) => (b'd', 0),
                Some(Generation::Stored(_)) => (0, b's'),
                Some(Generation::Virtual(_)) => (0, b'v'),
                None => (0, 0),
            };
            append(
                &mut rows,
                &mut bytes,
                vec![
                    Value::Integer(oid.into()),
                    Value::Text(column.name.clone()),
                    Value::Integer(ty.oid().into()),
                    Value::Integer(len),
                    Value::Integer(number.into()),
                    Value::Integer(i64::from(matches!(ty, Type::Array(_)))),
                    Value::Integer(
                        table
                            .and_then(|t| t.options.as_ref()?.base_modifiers.get(&i).copied())
                            .unwrap_or_else(|| ty.typmod())
                            .into(),
                    ),
                    Value::Bool(required),
                    Value::Bool(default),
                    Value::Byte(identity),
                    Value::Byte(generated),
                    Value::Bool(false),
                    Value::Integer(system_catalogs::collation(ty).into()),
                    catalog.namespaces.acls.column(oid, number),
                    Value::Byte(if kind == Some(b't') || table.is_some_and(|t| t.plain(i)) {
                        b'p'
                    } else if table.is_some_and(|t| t.main_storage(i)) {
                        b'm'
                    } else if table.is_some_and(|t| t.external(i)) {
                        b'e'
                    } else {
                        storage
                    }),
                    stats
                        .and_then(|s| s.get(&i))
                        .map_or(Value::Null, |v| Value::Integer((*v).into())),
                    C(
                        if table.is_some_and(|t| {
                            t.options
                                .as_ref()
                                .is_some_and(|opts| opts.pglz.contains(&i))
                        }) {
                            b'p'
                        } else {
                            0
                        },
                    ),
                    I(inherited as i64),
                    B(local),
                    C(align),
                    B(byval),
                    Value::Null,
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
            ("attstorage", Type::Char),
            ("attstattarget", Type::Int2),
            ("attcompression", Type::Char),
            ("attinhcount", Type::Int2),
            ("attislocal", Type::Bool),
            ("attalign", Type::Char),
            ("attbyval", Type::Bool),
            (
                "attfdwoptions",
                Type::Array(crate::sql::array::Element::Text),
            ),
        ],
        rows,
    ))
}

fn defaults(catalog: &Catalog) -> Result<Table> {
    let mut rows = Vec::new();
    let mut bytes = 0;
    for (name, table) in catalog.descriptors() {
        let oid = catalog
            .relation_oids
            .get(name)
            .ok_or_else(|| limit("missing table identity"))?;
        for (&i, default) in &table.defaults {
            if !default.has_definition() {
                continue;
            }
            let expression = default.node_tree(catalog, table.columns[i].ty)?;
            append(
                &mut rows,
                &mut bytes,
                vec![
                    Value::Integer(
                        default
                            .oid
                            .ok_or_else(|| limit("missing column default OID"))?
                            .into(),
                    ),
                    Value::Integer((*oid).into()),
                    Value::Integer((table.physical_slot(i) + 1) as i64),
                    expression,
                ],
            )?;
        }
    }
    Ok(relation(
        "pg_attrdef",
        &[
            ("oid", Type::Oid),
            ("adrelid", Type::Oid),
            ("adnum", Type::Int2),
            ("adbin", Type::PgNodeTree),
        ],
        rows,
    ))
}

fn index_view(catalog: &Catalog) -> Result<Table> {
    let definitions = catalog.index_definitions();
    let mut rows = Vec::new();
    let mut bytes = 0;
    let mut add = |schema: &str, table: &str, name: &str, oid: u32| {
        let def = definitions
            .get(oid)
            .ok_or_else(|| limit("missing index definition"))?;
        append(
            &mut rows,
            &mut bytes,
            vec![
                Value::Text(schema.into()),
                Value::Text(table.into()),
                Value::Text(name.into()),
                Value::Null,
                Value::Text(def.sql.clone()),
            ],
        )
    };
    for p in crate::sql::regclass::bootstrap::PRIMARY {
        add("pg_catalog", p.table, p.name, p.index)?;
    }
    for (name, table) in &catalog.tables {
        for index in table.index_names() {
            let oid = catalog
                .relation_oids
                .get(index)
                .ok_or_else(|| limit("missing index identity"))?;
            add("public", name, index, *oid)?;
        }
    }
    Ok(relation(
        "pg_indexes",
        &[
            ("schemaname", Type::Name),
            ("tablename", Type::Name),
            ("indexname", Type::Name),
            ("tablespace", Type::Name),
            ("indexdef", Type::Text),
        ],
        rows,
    ))
}

fn indexes(catalog: &Catalog) -> Result<Table> {
    use super::super::discovery::Kind::Int2Vector;
    let mut rows = Vec::new();
    let mut bytes = 0;
    use super::super::regclass;
    use Value::{Bool as B, Integer as I};
    for p in regclass::bootstrap::PRIMARY {
        let count = p.key.len() as i64;
        let cols = p
            .key
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        append(
            &mut rows,
            &mut bytes,
            vec![
                I(p.index.into()),
                I(p.rel.into()),
                I(count),
                I(count),
                B(true),
                B(false),
                B(true),
                B(true),
                B(true),
                B(true),
                B(true),
                B(false),
                Value::Scalar(Int2Vector, cols),
                B(false),
                B(false),
                Value::Null,
                index_attribute::bootstrap(p.rel, p.key),
                index_attribute::bootstrap_collations(p.rel, p.key),
                index_attribute::options(None, p.key.len()),
            ],
        )?;
    }
    let identity = |name: &str| {
        regclass::catalog_oid(name)
            .or_else(|| catalog.relation_oids.get(name).copied())
            .ok_or_else(|| limit("missing index or table identity"))
    };
    for (name, table) in &catalog.tables {
        if let Some((toast, index)) = table
            .options
            .as_ref()
            .and_then(|o| o.toast_oid.zip(o.toast_index))
        {
            // PostgreSQL's chunk key is a unique btree over chunk_id and chunk_seq.
            use super::super::discovery::Kind::OidVector;
            append(
                &mut rows,
                &mut bytes,
                vec![
                    I(index.into()),
                    I(toast.into()),
                    I(2),
                    I(2),
                    B(true),
                    B(false),
                    B(true),
                    B(true),
                    B(true),
                    B(true),
                    B(true),
                    B(false),
                    Value::Scalar(Int2Vector, "1 2".into()),
                    B(false),
                    B(false),
                    Value::Null,
                    Value::Scalar(OidVector, "1981 1978".into()),
                    Value::Scalar(OidVector, "0 0".into()),
                    index_attribute::options(None, 2),
                ],
            )?;
        }
        let primary_key = table.primary_key.as_ref();
        let oid = identity(name)?;
        let mut add = |index: &str,
                       attributes: &[usize],
                       keys: usize,
                       unique: bool,
                       primary: bool,
                       nulls_not_distinct: bool| {
            let index_oid = identity(index)?;
            let vector = attributes
                .iter()
                .map(|&a| {
                    a.checked_sub(1)
                        .map_or(0, |i| table.physical_slot(i) + 1)
                        .to_string()
                })
                .collect::<Vec<_>>()
                .join(" ");
            append(
                &mut rows,
                &mut bytes,
                vec![
                    Value::Integer(index_oid.into()),
                    Value::Integer(oid.into()),
                    Value::Integer(attributes.len() as i64),
                    Value::Integer(keys as i64),
                    Value::Bool(unique),
                    Value::Bool(nulls_not_distinct),
                    Value::Bool(primary),
                    Value::Bool(
                        !table.deferrable(index)
                            && (!primary || !primary_key.is_some_and(|key| key.deferred)),
                    ),
                    Value::Bool(
                        catalog.partition_index_valid(name, index)
                            && !table
                                .unique_indexes
                                .iter()
                                .any(|i| i.name == index && i.invalid),
                    ),
                    Value::Bool(
                        !table
                            .unique_indexes
                            .iter()
                            .any(|i| i.name == index && i.invalid),
                    ),
                    Value::Bool(true),
                    Value::Bool(
                        table
                            .gist_indexes
                            .iter()
                            .any(|i| i.name == index && i.exclusion)
                            || table.unique_indexes.iter().any(|i| {
                                i.name == index && i.constraint == Some(table_key::Kind::Exclusion)
                            }),
                    ),
                    Value::Scalar(Int2Vector, vector),
                    B(table.clustered() == Some(index)),
                    B(table.replica_index() == Some(index)),
                    index_attribute::predicate(table, index),
                    index_attribute::classes(catalog, table, index, &attributes[..keys]),
                    index_attribute::collations(catalog, table, index, &attributes[..keys]),
                    index_attribute::options(table.index_order(index), keys),
                ],
            )
        };
        if let Some(key) = primary_key {
            let columns: Vec<_> = key
                .columns
                .iter()
                .chain(&key.include)
                .map(|column| column + 1)
                .collect();
            add(&key.name, &columns, key.columns.len(), true, true, false)?;
        }
        for index in &table.unique_indexes {
            add(
                &index.name,
                &index.attributes(),
                index.columns.len(),
                index.constraint != Some(table_key::Kind::Exclusion),
                false,
                index.nulls_not_distinct,
            )?;
        }
        for index in &table.ordered_indexes {
            let (keys, columns) = index.attributes(table.columns.len());
            add(&index.name, &columns, keys, false, false, false)?;
        }
        for index in &table.gist_indexes {
            let mut attrs = vec![if index.range_offset.is_some() {
                0
            } else {
                index.column + 1
            }];
            if index.circle_radius.is_some() {
                attrs.insert(0, 0)
            }
            attrs.extend(index.additional.iter().map(|i| i + 1));
            attrs.extend(index.overlap.map(|i| i + 1));
            let keys = attrs.len();
            attrs.extend(index.include.iter().map(|i| i + 1));
            add(&index.name, &attrs, keys, false, false, false)?;
        }
        for index in &table.brin_indexes {
            let attrs: Vec<_> = if index.expression.is_some() {
                vec![0]
            } else {
                index.columns().into_iter().map(|i| i + 1).collect()
            };
            add(&index.name, &attrs, attrs.len(), false, false, false)?;
        }
        for index in &table.gin_indexes {
            let attrs: Vec<_> = index.columns().map(|i| i + 1).collect();
            add(&index.name, &attrs, attrs.len(), false, false, false)?;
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
            ("indisexclusion", Type::Bool),
            ("indkey", Type::Scalar(Int2Vector)),
            ("indisclustered", Type::Bool),
            ("indisreplident", Type::Bool),
            ("indpred", Type::PgNodeTree),
            (
                "indclass",
                Type::Scalar(crate::sql::discovery::Kind::OidVector),
            ),
            (
                "indcollation",
                Type::Scalar(crate::sql::discovery::Kind::OidVector),
            ),
            ("indoption", Type::Scalar(Int2Vector)),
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
    for (index, parent) in &catalog.partitions.indexes {
        let id = |n: &String| {
            catalog
                .relation_oids
                .get(n)
                .map(|id| Value::Integer((*id).into()))
                .ok_or_else(|| limit("missing partition index"))
        };
        append(
            &mut rows,
            &mut bytes,
            vec![
                id(index)?,
                id(parent)?,
                Value::Integer(1),
                Value::Bool(false),
            ],
        )?;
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

impl Catalog {
    pub(in crate::sql) fn set_lock_snapshot(&mut self, rows: Vec<Vec<Value>>) {
        self.column_catalogs.locks = CachedTable::from(relation(
            "pg_locks",
            &[
                ("locktype", Type::Text),
                ("database", Type::Oid),
                ("classid", Type::Oid),
                ("objid", Type::Oid),
                ("objsubid", Type::Int2),
                ("pid", Type::Int4),
                ("mode", Type::Text),
                ("granted", Type::Bool),
                ("relation", Type::Oid),
                ("page", Type::Int4),
                ("tuple", Type::Int2),
                ("virtualxid", Type::Text),
                ("virtualtransaction", Type::Text),
            ],
            rows,
        ));
    }
}

fn extra_catalog(catalog: &Catalog, name: &str) -> Table {
    use Type::{AclArray, Bytea, Int4, Oid, Text};
    use Value::Integer as I;
    match name {
        "pg_largeobject" => relation(
            name,
            &[("loid", Oid), ("pageno", Int4), ("data", Bytea)],
            catalog.objects.pages(),
        ),
        "pg_largeobject_metadata" => relation(
            name,
            &[("oid", Oid), ("lomowner", Oid), ("lomacl", AclArray)],
            catalog.objects.metadata(|owner, public| {
                let (name, _) = catalog.effective_role(Some(owner))?;
                Ok(super::privileges::large_object_acl(name, public))
            }),
        ),
        "pg_replication_origin" => relation(name, &[("roident", Oid), ("roname", Text)], vec![]),
        "pg_shdepend" => {
            let rows = catalog
                .tables
                .keys()
                .filter_map(|n| {
                    let oid = *catalog.relation_oids.get(n)?;
                    let owner = catalog.relation_owner(oid);
                    (owner >= 16384).then(|| {
                        vec![
                            I(catalog.database_oid.into()),
                            I(1259),
                            I(oid.into()),
                            I(0),
                            I(1260),
                            I(owner.into()),
                            Value::Byte(b'o'),
                        ]
                    })
                })
                .collect();
            relation(
                name,
                &[
                    ("dbid", Oid),
                    ("classid", Oid),
                    ("objid", Oid),
                    ("objsubid", Int4),
                    ("refclassid", Oid),
                    ("refobjid", Oid),
                    ("deptype", Type::Char),
                ],
                rows,
            )
        }
        _ => unreachable!(),
    }
}

impl Catalog {
    pub(in crate::sql) fn with_zone_views(
        &self,
        context: EvaluationContext,
        group: &str,
    ) -> Result<Self> {
        let mut catalog = self.clone();
        let (zones, abbrevs) = crate::sql::timezone::views::rows(context, group)?;
        let fields = [
            ("name", Type::Text),
            ("abbrev", Type::Text),
            (
                "utc_offset",
                Type::Scalar(crate::sql::discovery::Kind::Interval),
            ),
            ("is_dst", Type::Bool),
        ];
        catalog.column_catalogs.zones =
            Some(Box::new(relation("pg_timezone_names", &fields, zones)));
        catalog.column_catalogs.abbrevs = Some(Box::new(relation(
            "pg_timezone_abbrevs",
            &fields[1..],
            abbrevs,
        )));
        Ok(catalog)
    }
    pub(in crate::sql) fn with_runtime_stats(&self) -> Result<Self> {
        use Value::Integer as I;
        let mut catalog = self.clone();
        let (records, bytes) = *crate::storage::WAL_TOTALS.lock().unwrap();
        let bytes = Value::Numeric(crate::sql::numeric::input(&bytes.to_string())?);
        catalog.column_catalogs.wal = Some(Box::new(relation(
            "pg_stat_wal",
            &[
                ("wal_records", Type::Int8),
                ("wal_fpi", Type::Int8),
                ("wal_bytes", Type::Numeric),
                ("wal_buffers_full", Type::Int8),
                ("stats_reset", Type::Timestamptz(None)),
            ],
            vec![vec![I(records), I(0), bytes, I(0), Value::Null]],
        )));
        let (hits, reads) = crate::sql::txid::status_counts();
        catalog.column_catalogs.slru = Some(Box::new(relation(
            "pg_stat_slru",
            &[
                ("name", Type::Text),
                ("blks_zeroed", Type::Int8),
                ("blks_hit", Type::Int8),
                ("blks_read", Type::Int8),
                ("blks_written", Type::Int8),
                ("blks_exists", Type::Int8),
                ("flushes", Type::Int8),
                ("truncates", Type::Int8),
                ("stats_reset", Type::Timestamptz(None)),
            ],
            vec![vec![
                Value::Text("transaction".into()),
                I(0),
                I(hits),
                I(reads),
                I(0),
                I(0),
                I(0),
                I(0),
                Value::Null,
            ]],
        )));
        Ok(catalog)
    }
    pub(in crate::sql) fn with_planner_settings(&self, rows: Vec<Vec<Value>>) -> Self {
        let mut catalog = self.clone();
        catalog.column_catalogs.settings = Some(Box::new(relation(
            "pg_settings",
            &[
                ("name", Type::Text),
                ("setting", Type::Text),
                ("unit", Type::Text),
                ("category", Type::Text),
                ("short_desc", Type::Text),
                ("extra_desc", Type::Text),
                ("context", Type::Text),
                ("vartype", Type::Text),
                ("source", Type::Text),
                ("min_val", Type::Text),
                ("max_val", Type::Text),
                ("enumvals", Type::Array(crate::sql::array::Element::Text)),
                ("boot_val", Type::Text),
                ("reset_val", Type::Text),
                ("sourcefile", Type::Text),
                ("sourceline", Type::Int4),
                ("pending_restart", Type::Bool),
            ],
            rows,
        )));
        catalog
    }
    pub(in crate::sql) fn with_memory_contexts(&self, rows: Vec<Vec<Value>>) -> Self {
        let mut catalog = self.clone();
        catalog.column_catalogs.memory = Some(Box::new(relation(
            "pg_backend_memory_contexts",
            &[
                ("name", Type::Text),
                ("ident", Type::Text),
                ("type", Type::Text),
                ("level", Type::Int4),
                ("path", Type::Array(crate::sql::array::Element::Int4)),
                ("total_bytes", Type::Int8),
                ("total_nblocks", Type::Int8),
                ("free_bytes", Type::Int8),
                ("free_chunks", Type::Int8),
                ("used_bytes", Type::Int8),
            ],
            rows,
        )));
        catalog
    }
    pub(in crate::sql) fn with_cursors(&self, rows: Vec<Vec<Value>>) -> Self {
        let mut catalog = self.clone();
        catalog.column_catalogs.cursors = Some(Box::new(relation(
            "pg_cursors",
            &[
                ("name", Type::Text),
                ("is_holdable", Type::Bool),
                ("is_binary", Type::Bool),
                ("is_scrollable", Type::Bool),
            ],
            rows,
        )));
        catalog
    }
    pub(in crate::sql) fn with_sql_prepared(&self, rows: Vec<Vec<Value>>) -> Self {
        let mut catalog = self.clone();
        catalog.column_catalogs.prepared = Some(Box::new(relation(
            "pg_prepared_statements",
            &[
                ("name", Type::Text),
                ("statement", Type::Text),
                ("prepare_time", Type::Timestamptz(None)),
                ("parameter_types", Type::RegtypeArray),
                ("result_types", Type::RegtypeArray),
                ("from_sql", Type::Bool),
                ("generic_plans", Type::Int8),
                ("custom_plans", Type::Int8),
            ],
            rows,
        )));
        catalog
    }
}

#[cfg(test)]
#[test]
fn dynamic_snapshot_charges_cache_only_when_referenced() {
    let mut catalog = Catalog::default();
    execute(
        crate::sql::parser::parse("CREATE SEQUENCE bound_seq").unwrap(),
        &mut catalog,
    )
    .unwrap();
    for (sql, uses_cache) in [
        ("SELECT 1", false),
        ("SELECT seqrelid FROM pg_sequence", true),
    ] {
        let Statement::Select(select) = crate::sql::parser::parse(sql).unwrap() else {
            panic!()
        };
        let snapshot = catalog.snapshot_for_select(&select, MAX_BYTES).unwrap();
        assert_eq!(
            snapshot.catalog().column_catalogs.links.get().is_some(),
            uses_cache
        );
        if uses_cache {
            let table = snapshot
                .catalog()
                .column_catalogs
                .get("pg_sequence", snapshot.catalog())
                .unwrap()
                .unwrap();
            assert_eq!(table.rows.len(), 1);
        }
        assert!(
            catalog
                .snapshot_for_select(&select, snapshot.payload_bytes() - 1)
                .is_err()
        );
    }
}
