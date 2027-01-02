use super::*;
use crate::sql::parser::{self, IndexClass};

pub(in crate::sql::engine) fn resolve(
    catalog: &Catalog,
    class: &IndexClass,
    ty: Type,
) -> Result<()> {
    let name = &class.name;
    if let Some(schema) = &name.schema {
        if !name.catalog_visible() && catalog.namespaces.oid(schema).is_none() {
            return Err(SqlError::new(
                "3F000",
                format!("schema \"{schema}\" does not exist"),
            ));
        }
    }
    let missing = || {
        SqlError::new(
            "42704",
            format!("operator class \"{name}\" does not exist for access method \"hash\""),
        )
    };
    if !name.catalog_visible() {
        return Err(missing());
    }
    let accepted = match name.name.as_str() {
        "int2_ops" => ty == Type::Int2,
        "int4_ops" => ty == Type::Int4,
        "int8_ops" => ty == Type::Int8,
        "text_ops" => matches!(ty, Type::Text | Type::Varchar(_)),
        "name_ops" => ty == Type::Name,
        "float4_ops" => ty == Type::Float4,
        "float8_ops" => ty == Type::Float8,
        "range_ops" => ty == Type::Range(crate::sql::ranges::Kind::Numeric),
        "multirange_ops" => ty == crate::sql::ranges::multirange::NUMERIC,
        "uuid_ops" => ty == Type::Uuid,
        "enum_ops" => matches!(ty, Type::Enum(_)),
        "macaddr_ops" | "macaddr8_ops" => ty.is_mac() && name.name == format!("{}_ops", ty.name()),
        _ => return Err(missing()),
    };
    if !accepted {
        return Err(SqlError::new(
            "42804",
            format!(
                "operator class \"{name}\" does not accept data type {}",
                ty.display_name()
            ),
        ));
    }
    if class.options {
        return Err(SqlError::new(
            "22023",
            format!("operator class {} has no options", name.name),
        ));
    }
    Ok(())
}

fn bytes(value: &[u8]) -> Key {
    Key::Hash(value.iter().fold(2166136261u32, |h, &b| {
        (h ^ u32::from(b)).wrapping_mul(16777619)
    }))
}

pub(super) fn key(value: &Value) -> Option<Key> {
    Some(match value {
        Value::Range(range) if range.kind == crate::sql::ranges::Kind::Numeric => {
            // Reuse the flags and length framing of range_send. Endpoint
            // display scale must not separate equal ranges into different buckets.
            let key = range
                .binary(|value| match value {
                    Value::Numeric(n) => Ok(n.equality_key()),
                    _ => Err(limit("invalid numeric range endpoint")),
                })
                .ok()?;
            bytes(&key)
        }
        Value::MultiRange(parts) => {
            // Combine fixed-width component hashes in order. As for a
            // single range, the heap equality recheck resolves collisions.
            let mut hashes = Vec::with_capacity(parts.len() * 4);
            for part in parts {
                if !matches!(part, Value::Range(_)) {
                    return None;
                }
                let Key::Hash(hash) = key(part)? else {
                    return None;
                };
                hashes.extend_from_slice(&hash.to_le_bytes());
            }
            bytes(&hashes)
        }
        Value::Uuid(v) => bytes(v.as_bytes()),
        Value::Scalar(crate::sql::discovery::Kind::Xid8, text) => {
            bytes(&text.parse::<u64>().ok()?.to_le_bytes())
        }
        Value::Enum(v) => enum_hash(v),
        Value::Scalar(kind, text) if Type::Scalar(*kind).is_mac() => bytes(text.as_bytes()),
        Value::Text(s) => bytes(s.as_bytes()),
        Value::Integer(n) => bytes(&n.to_le_bytes()),
        Value::Float4(v) => float_key(v.get().into()),
        Value::Float8(v) => float_key(v.get()),
        _ => return None,
    })
}

fn float_key(n: f64) -> Key {
    // Equality groups signed zero and all NaN payloads together.
    let n = if n == 0.0 {
        0.0
    } else if n.is_nan() {
        f64::NAN
    } else {
        n
    };
    bytes(&n.to_le_bytes())
}

impl Definition {
    pub(in crate::sql::engine) fn hash(
        name: String,
        columns: &[usize],
        table: &Table,
        predicate: Option<String>,
        fillfactor: Option<u8>,
        sort_kb: u32,
    ) -> Result<Self> {
        let &[column] = columns else {
            return Err(SqlError::new("0A000", "expected one hash key"));
        };
        let equality = if let Some(sql) = predicate {
            let expr = parser::stored_expression(&sql)?;
            let bound = bind::bind(&expr, &table.columns)?;
            let unsupported = || {
                SqlError::new(
                    "0A000",
                    "partial hash indexes require integer equality on the indexed key",
                )
            };
            let Kind::Binary(op, left, right) = bound.kind else {
                return Err(unsupported());
            };
            let (Kind::Column(slot), Kind::Literal(Value::Integer(n))) = (left.kind, right.kind)
            else {
                return Err(unsupported());
            };
            if slot != column || op != "=" {
                return Err(unsupported());
            }
            Some(n)
        } else {
            None
        };
        Self {
            name,
            hash: true,
            pending: Vec::new(),
            pending_limit: None,
            fastupdate: None,
            class: None,
            column,
            additional: Vec::new(),
            equality,
            fillfactor,
            buckets: Default::default(),
            postings: Arc::default(),
            validated: OnceLock::new(),
        }
        .build_postings(table, sort_kb)
    }

    pub(in crate::sql::engine) fn rebuild(self, table: &Table) -> Result<Self> {
        self.build_postings(table, 0)
    }
    pub(super) fn build_postings(mut self, table: &Table, sort_kb: u32) -> Result<Self> {
        self.pending.clear();
        self.check_column(table)?;
        self.buckets.take();
        let mut budget = MAX_BYTES;
        self.validated.take();
        self.postings = Arc::new(extract(&self, &table.rows, 0, &mut budget, sort_kb)?);
        Ok(self)
    }

    pub(in crate::sql::engine) fn suffix(&self, column: &str) -> String {
        if !self.hash {
            return self.gin_suffix();
        }
        let mut suffix = self
            .fillfactor
            .map_or_else(String::new, |n| format!(" WITH (fillfactor='{n}')"));
        if let Some(n) = self.equality {
            suffix.push_str(&format!(" WHERE ({column} = {n})"));
        }
        suffix
    }

    pub(in crate::sql::engine) fn usable(&self, value: &Value) -> bool {
        self.equality.is_none_or(|n| value == &Value::Integer(n)) && key(value).is_some()
    }

    fn bucket_count(&self, rows: usize) -> usize {
        // Target one 8 KiB page of postings per bucket.
        let load = usize::from(self.fillfactor.unwrap_or(75).clamp(10, 100));
        let entries = (8192 * load / 100) / std::mem::size_of::<Posting>();
        rows.div_ceil(entries).next_power_of_two()
    }

    pub(super) fn directory_bytes(&self, rows: usize) -> usize {
        if self.hash {
            (self.bucket_count(rows) + 1) * std::mem::size_of::<usize>()
        } else {
            0
        }
    }

    fn directory(&self) -> &[usize] {
        self.buckets.get_or_init(|| {
            let count = self.bucket_count(self.postings.len());
            (0..=count)
                .map(|bucket| {
                    let boundary = (bucket as u64) << 32;
                    self.postings.partition_point(
                        |(k, _)| matches!(k,Key::Hash(h) if u64::from(*h)*(count as u64)<boundary),
                    )
                })
                .collect()
        })
    }

    pub(in crate::sql::engine) fn matches(
        &self,
        value: &Value,
    ) -> impl Iterator<Item = usize> + '_ {
        let Key::Hash(h) = key(value).expect("bound hash key") else {
            unreachable!()
        };
        let directory = self.directory();
        let bucket = ((u64::from(h) * (directory.len() - 1) as u64) >> 32) as usize;
        self.postings[directory[bucket]..directory[bucket + 1]]
            .iter()
            .filter_map(move |(k, pos)| (*k == Key::Hash(h)).then_some(*pos))
    }
}

pub(in crate::sql::engine) fn maintain(
    catalog: &mut Catalog,
    name: RelationName,
    fillfactor: Option<u8>,
    context: EvaluationContext,
) -> Result<Output> {
    require_writable_with_path(&name, context.search_path, "index")?;
    if fillfactor.is_none()
        && catalog.relation_identity(&name)?.kind != relation_identity::RelationKind::Index
    {
        return Err(SqlError::new(
            "42809",
            format!(r#""{}" is not an index"#, name.name),
        ));
    }
    let mut staged = catalog.clone();
    for table in staged.tables.values_mut() {
        if fillfactor.is_none()
            && let Some(primary) = table.primary_key.as_ref().filter(|pk| pk.name == name.name)
        {
            primary.validate(table)?;
        } else if fillfactor.is_none()
            && let Some(pos) = table
                .unique_indexes
                .iter()
                .position(|idx| idx.name == name.name)
        {
            // These key sets are derived from the heap. Validate the replacement
            // before promoting an invalid index or changing its file identity.
            let mut replacement = table.unique_indexes[pos].clone();
            replacement.invalid = false;
            replacement
                .keys(table)
                .map_err(|e| crate::sql::engine::index::build_error(e, &name.name))?;
            table.unique_indexes[pos] = replacement;
        } else if let Some(index) = table.gist_indexes.iter_mut().find(|i| {
            i.name == name.name
                && (i.partitioned
                    || fillfactor.is_none()
                    || matches!(
                        table.columns[i.column].ty,
                        crate::sql::geometry::spatial::POINT
                            | crate::sql::geometry::spatial::BOX
                            | Type::Scalar(
                                crate::sql::discovery::Kind::Circle
                                    | crate::sql::discovery::Kind::Polygon
                            )
                    ))
        }) {
            if fillfactor.is_some() {
                index.fillfactor = fillfactor;
            }
            index.invalidate();
        } else if let Some(pos) = table
            .ordered_indexes
            .iter()
            .position(|i| i.name.as_ref() == name.name)
        {
            if let Some(factor) = fillfactor {
                table.ordered_indexes[pos].fillfactor = Some(factor);
            } else {
                let mut idx = table.ordered_indexes[pos].clone();
                idx.rebuild_with_context(table, context)?;
                table.ordered_indexes[pos] = idx;
            }
            staged.class_catalog.take();
        } else if let Some(pos) = table
            .gin_indexes
            .iter()
            .position(|i| i.name == name.name && i.hash)
        {
            let mut index = table.gin_indexes[pos].clone();
            if let Some(factor) = fillfactor {
                index.fillfactor = Some(factor);
                index.buckets.take();
            } else {
                index = index.rebuild(table)?;
            }
            table.gin_indexes[pos] = index;
        } else {
            continue;
        }
        if fillfactor.is_none()
            && !staged.tables.iter().any(|(owner, t)| {
                staged.partitioned(owner) && t.index_names().any(|idx| idx == name.name)
            })
        {
            staged.rewrite_index_node(&name.name)?;
        }
        staged.column_catalogs = Default::default();
        staged.validate()?;
        *catalog = staged;
        return Ok(Output::command(if fillfactor.is_some() {
            "ALTER INDEX"
        } else {
            "REINDEX"
        }));
    }
    if catalog.relation_oids.contains_key(&name.name) {
        return Err(SqlError::new(
            "0A000",
            "only hash and SP-GiST index maintenance is supported",
        ));
    }
    Err(SqlError::new(
        "42P01",
        format!("relation \"{name}\" does not exist"),
    ))
}

#[test]
fn hash_candidates_include_collisions_and_resize_on_maintenance() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    run("CREATE TABLE keys (val text)", &mut catalog).unwrap();
    run(
        "INSERT INTO keys SELECT 'costarring' FROM generate_series(1, 75) i",
        &mut catalog,
    )
    .unwrap();
    run(
        "CREATE INDEX by_val ON keys USING hash (val) WITH (fillfactor=100)",
        &mut catalog,
    )
    .unwrap();
    let index = &catalog.tables["keys"].gin_indexes[0];
    let probe = Value::Text("liquid".into());
    assert_eq!(index.matches(&probe).count(), 75);
    assert_eq!(index.directory().len(), 2);
    run("ALTER INDEX by_val SET (fillfactor=10)", &mut catalog).unwrap();
    run("INSERT INTO keys VALUES ('liquid')", &mut catalog).unwrap();
    let index = &catalog.tables["keys"].gin_indexes[0];
    assert_eq!(index.matches(&probe).count(), 76);
    assert!(index.directory().len() > 2);
}
