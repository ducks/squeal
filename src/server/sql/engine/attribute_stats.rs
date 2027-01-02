mod domain;
mod slots;
use super::*;
use crate::sql::{
    array::{self, Element},
    attribute_args::Stats,
    float4::Float4,
};

const FIELDS: [(&str, Type); 13] = [
    ("null_frac", Type::Float4),
    ("avg_width", Type::Int4),
    ("n_distinct", Type::Float4),
    ("most_common_vals", Type::AnyArray),
    ("most_common_freqs", Type::Array(Element::Float4)),
    ("histogram_bounds", Type::AnyArray),
    ("correlation", Type::Float4),
    ("most_common_elems", Type::AnyArray),
    ("most_common_elem_freqs", Type::Array(Element::Float4)),
    ("elem_count_histogram", Type::Array(Element::Float4)),
    ("range_length_histogram", Type::AnyArray),
    ("range_empty_frac", Type::Float4),
    ("range_bounds_histogram", Type::AnyArray),
];
type Fields = [Value; FIELDS.len()];

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub(super) column: usize,
    #[serde(default)]
    order: [u8; 5],
    pub(super) inherited: bool,
    // A cleared entry masks a pre-existing ANALYZE sample.
    fields: Option<Box<Fields>>,
}
impl Entry {
    pub(super) fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.fields.as_ref().map_or(0, |f| {
                size_of::<Fields>() + f.iter().map(Value::bytes).sum::<usize>()
            })
    }
}

fn initial(frac: f32) -> Fields {
    let mut values = std::array::from_fn(|_| Value::Null);
    values[0] = Value::Float4(Float4::new(frac));
    values[1] = Value::Integer(0);
    values[2] = Value::Float4(Float4::new(0.));
    values
}
fn element(name: &str, ty: Type) -> Option<Element> {
    let ty = match ty {
        Type::Domain(d) => d.base(),
        _ => ty,
    };
    match name {
        "most_common_elems" => match ty {
            Type::Array(e) => Some(e),
            Type::TsVector => Some(Element::Text),
            _ => None,
        },
        "range_length_histogram" => Some(Element::Float8),
        "range_bounds_histogram" => match ty {
            Type::Int4Range | Type::Int4MultiRange => Some(Element::Int4Range),
            Type::Range(k) => Element::from_type(Type::Range(k)),
            Type::MultiRange(k) => Element::from_type(Type::Range(k.range())),
            _ => None,
        },
        _ => Element::from_type(ty),
    }
}
fn valid_array(a: &array::Array, e: Element) -> bool {
    a.dimensions.len() == 1 && !a.values.contains(&Value::Null) && array::valid(a, e)
}
pub(super) fn valid(t: &Table) -> bool {
    valid_entries(&t.attribute_stats, |i| t.columns.get(i).map(|col| col.ty))
}

pub(super) fn valid_entries(
    entries: &[Entry],
    mut type_at: impl FnMut(usize) -> Option<Type>,
) -> bool {
    let mut keys = BTreeSet::new();
    for s in entries {
        let Some(column_type) = type_at(s.column) else {
            return false;
        };
        if !keys.insert((s.column, s.inherited)) {
            return false;
        }
        let Some(fields) = s.fields.as_ref() else {
            if s.order != [0; 5] {
                return false;
            }
            continue;
        };
        if slots::ordered(s.order, fields).is_err() {
            return false;
        }
        for (i, ((name, ty), v)) in FIELDS.iter().zip(fields.iter()).enumerate() {
            let ok = match (ty, v) {
                (_, Value::Null) => i >= 3,
                (Type::AnyArray, Value::Array(a)) => {
                    element(name, column_type).is_some_and(|e| valid_array(a, e))
                }
                (Type::Array(e), Value::Array(a)) => valid_array(a, *e),
                _ => stored_value_valid(v, *ty),
            };
            if !ok {
                return false;
            }
        }
        for (a, b) in [(3, 4), (7, 8), (10, 11)] {
            if (fields[a] == Value::Null) != (fields[b] == Value::Null) {
                return false;
            }
        }
        if let (Value::Array(a), Value::Array(b)) = (&fields[3], &fields[4]) {
            if a.values.len() != b.values.len() {
                return false;
            }
        }
    }
    true
}

pub(super) fn analyzed_key(
    column: usize,
    total: usize,
    nulls: usize,
    width: usize,
    distinct: usize,
) -> Entry {
    let mut fields = initial(nulls as f32 / total as f32);
    fields[1] = Value::Integer(width as i64);
    // The index covers the entire observed population. As in ANALYZE, large
    // distinct counts are stored as a negative proportion of that population.
    let estimate = if distinct * 10 > total {
        -(distinct as f32 / total as f32)
    } else {
        distinct as f32
    };
    fields[2] = Value::Float4(Float4::new(estimate));
    Entry {
        column,
        order: [0; 5],
        inherited: false,
        fields: Some(Box::new(fields)),
    }
}

fn sample(t: &Table, i: usize) -> Option<Fields> {
    t.null_counts
        .as_ref()
        .map(|(n, counts)| initial(counts[i] as f32 / *n as f32))
}
pub(super) fn view(
    catalog: &Catalog,
    temporary: Option<&Catalog>,
    physical: bool,
) -> Result<Table> {
    let mut rows = Vec::new();
    let mut bytes = 0;
    for db in std::iter::once(catalog).chain(temporary) {
        for (key, t) in &db.tables {
            if t.null_counts.is_none()
                && t.attribute_stats.is_empty()
                && t.unique_indexes
                    .iter()
                    .all(|idx| idx.attribute_stats.is_empty())
                && t.ordered_indexes
                    .iter()
                    .all(|idx| idx.attribute_stats.is_empty())
            {
                continue;
            }
            let (schema, name) = if let Some((id, name)) = scoped::unpack(key) {
                (
                    db.namespaces
                        .by_oid(id)
                        .ok_or_else(|| limit("missing statistics schema"))?,
                    name,
                )
            } else {
                (
                    if db.temporary.is_some() {
                        "pg_temp"
                    } else {
                        "public"
                    },
                    key.as_str(),
                )
            };
            let mut emit = |key: &str,
                            name: &str,
                            columns: &[Column],
                            entries: &[Entry],
                            heap: bool|
             -> Result<()> {
                for (i, c) in columns.iter().enumerate() {
                    for inherited in [false, true] {
                        let entry = entries
                            .iter()
                            .find(|s| s.column == i && s.inherited == inherited);
                        let fields = match entry {
                            Some(entry) => entry.fields.as_deref().cloned(),
                            None if !inherited && heap => sample(t, i),
                            _ => None,
                        };
                        let Some(values) = fields else {
                            continue;
                        };
                        if physical {
                            let order = entry.map_or([0; 5], |s| s.order);
                            let row = slots::row(
                                db.relation_oids[key],
                                if heap { t.physical_slot(i) } else { i },
                                inherited,
                                c.ty,
                                order,
                                values,
                            )?;
                            column_catalogs::append(&mut rows, &mut bytes, row)?;
                            continue;
                        }
                        let mut row = vec![
                            Value::Text(schema.into()),
                            Value::Text(name.into()),
                            Value::Text(c.name.clone()),
                            Value::Bool(inherited),
                        ];
                        row.extend(values);
                        column_catalogs::append(&mut rows, &mut bytes, row)?;
                    }
                }
                Ok(())
            };
            emit(key, name, &t.columns, &t.attribute_stats, true)?;
            for (key, stats) in t
                .ordered_indexes
                .iter()
                .map(|idx| (idx.name.as_ref(), &idx.attribute_stats))
                .chain(
                    t.unique_indexes
                        .iter()
                        .map(|idx| (idx.name.as_str(), &idx.attribute_stats)),
                )
            {
                if stats.is_empty() {
                    continue;
                }
                let columns = index_attribute::index_columns(db, t, key)
                    .ok_or_else(|| limit("missing index statistics columns"))?;
                let name = scoped::unpack(key).map_or(key, |(_, name)| name);
                emit(key, name, &columns, stats, false)?;
            }
        }
    }
    if physical {
        return Ok(slots::table(rows));
    }
    let mut columns = vec![
        ("schemaname", Type::Name),
        ("tablename", Type::Name),
        ("attname", Type::Name),
        ("inherited", Type::Bool),
    ];
    columns.extend(FIELDS);
    Ok(column_catalogs::relation("pg_stats", &columns, rows))
}
fn column(table: Option<&Table>, columns: &[Column], args: &Stats, clear: bool) -> Result<usize> {
    let rel = &args.name;
    let action = if clear { "clear" } else { "modify" };
    let system = ["ctid", "xmin", "cmin", "xmax", "cmax", "tableoid"];
    let unavailable = |name: &str| {
        SqlError::new(
            "0A000",
            format!("cannot {action} statistics on system column \"{name}\""),
        )
    };
    match (&args.attname, args.attnum) {
        (Some(_), Some(_)) => Err(SqlError::new(
            "22023",
            "cannot specify both \"attname\" and \"attnum\"",
        )),
        (None, None) => Err(SqlError::new(
            "22023",
            "must specify either \"attname\" or \"attnum\"",
        )),
        (Some(name), _) if system.contains(&name.as_str()) => Err(unavailable(name)),
        (Some(name), _) => columns.iter().position(|c| c.name == *name).ok_or_else(|| {
            SqlError::new(
                "42703",
                format!("column \"{name}\" of relation \"{rel}\" does not exist"),
            )
        }),
        (_, Some(n @ -6..=-1)) => Err(unavailable(system[(-n - 1) as usize])),
        (_, Some(n)) if n > 0 => (0..columns.len())
            .find(|&i| table.map_or(i, |t| t.physical_slot(i)) + 1 == n as usize)
            .ok_or_else(|| {
                SqlError::new(
                    "42703",
                    format!("column {n} of relation \"{rel}\" does not exist"),
                )
            }),
        (_, Some(n)) => Err(SqlError::new(
            "42703",
            format!("column {n} of relation \"{rel}\" does not exist"),
        )),
    }
}
fn entries_mut(table: &mut Table, index: Option<usize>) -> &mut Vec<Entry> {
    match index {
        Some(i) => &mut table.ordered_indexes[i].attribute_stats,
        None => &mut table.attribute_stats,
    }
}
impl Catalog {
    pub(in crate::sql) fn update_attribute_stats(
        &mut self,
        oid: u32,
        args: Stats,
        clear: bool,
        notices: &mut Vec<SqlError>,
        context: EvaluationContext,
    ) -> Result<bool> {
        let key = self
            .relation_oids
            .iter()
            .find_map(|(k, &id)| (id == oid).then_some(k))
            .ok_or_else(|| limit("unknown statistics relation"))?;
        let mut index = None;
        let (owner, cols) = if let Some(t) = self.tables.get(key) {
            (key.clone(), t.columns.clone())
        } else {
            let (owner, t, pos) = self
                .tables
                .iter()
                .find_map(|(name, t)| {
                    t.ordered_indexes
                        .iter()
                        .position(|i| i.name.as_ref() == key)
                        .map(|pos| (name, t, pos))
                })
                .ok_or_else(|| SqlError::new("0A000", "unsupported index statistics target"))?;
            index = Some(pos);
            (
                owner.clone(),
                index_attribute::index_columns(self, t, key)
                    .ok_or_else(|| limit("missing index columns"))?,
            )
        };
        let i = column(self.tables.get(key), &cols, &args, clear)?;
        let t = &self.tables[&owner];
        if let Some(pos) = index {
            if t.ordered_indexes[pos].attributes(t.columns.len()).1.get(i) != Some(&0) {
                return Err(SqlError::new(
                    "0A000",
                    "statistics updates require expression index keys",
                ));
            }
        }
        let entries = index.map_or(&t.attribute_stats, |pos| {
            &t.ordered_indexes[pos].attribute_stats
        });
        let inherited = args.require_inherited()?;
        let position = entries
            .iter()
            .position(|s| s.column == i && s.inherited == inherited);
        let before = notices.len();
        let fields = if clear {
            None
        } else {
            let mut values = match position {
                Some(n) => entries[n].fields.as_deref().cloned(),
                None if !inherited && index.is_none() => sample(t, i),
                _ => None,
            }
            .unwrap_or_else(|| initial(0.));
            update(
                &mut values,
                &cols[i],
                args.values,
                notices,
                context,
                |values, notices| domain::check(self, &owner, &cols[i], values, notices, context),
            )?;
            Some(Box::new(values))
        };
        let order = match &fields {
            Some(f) => slots::ordered(position.map_or([0; 5], |n| entries[n].order), f)?,
            None => [0; 5],
        };
        let mask = index.is_none() && !inherited && t.null_counts.is_some();
        let entries = entries_mut(self.tables.get_mut(&owner).unwrap(), index);
        let old = position.map(|n| entries.remove(n));
        if fields.is_some() || mask {
            entries.push(Entry {
                column: i,
                order,
                inherited,
                fields,
            });
        }
        if let Err(error) = self.validate_local() {
            let entries = entries_mut(self.tables.get_mut(&owner).unwrap(), index);
            entries.retain(|s| s.column != i || s.inherited != inherited);
            entries.extend(old);
            return Err(error);
        }
        self.column_catalogs.invalidate_stats();
        Ok(args.success && before == notices.len())
    }
}

fn update(
    old: &mut Fields,
    col: &Column,
    mut supplied: BTreeMap<String, Value>,
    warnings: &mut Vec<SqlError>,
    context: EvaluationContext,
    check: impl Fn(&[Value], &mut Vec<SqlError>) -> Result<()>,
) -> Result<()> {
    let invalid = |message: String| SqlError::new("22023", message);
    for name in [
        "most_common_freqs",
        "most_common_elem_freqs",
        "elem_count_histogram",
    ] {
        if let Some(Value::Array(a)) = supplied.get(name) {
            let error = if a.dimensions.len() != 1 {
                Some(format!(
                    "argument \"{name}\" must not be a multidimensional array"
                ))
            } else if a.values.contains(&Value::Null) {
                Some(format!(
                    "argument \"{name}\" array must not contain null values"
                ))
            } else {
                None
            };
            if let Some(message) = error {
                warnings.push(invalid(message));
                supplied.remove(name);
                match name {
                    "most_common_freqs" => {
                        supplied.remove("most_common_vals");
                    }
                    "most_common_elem_freqs" => {
                        supplied.remove("most_common_elems");
                    }
                    _ => {}
                }
            }
        }
    }
    for (a, b) in [
        ("most_common_vals", "most_common_freqs"),
        ("most_common_elems", "most_common_elem_freqs"),
        ("range_length_histogram", "range_empty_frac"),
    ] {
        if supplied.contains_key(a) != supplied.contains_key(b) {
            let (missing, present) = if supplied.contains_key(a) {
                (b, a)
            } else {
                (a, b)
            };
            warnings.push(invalid(format!(
                "argument \"{missing}\" must be specified when argument \"{present}\" is specified"
            )));
            supplied.remove(present);
        }
    }
    if (supplied.contains_key("most_common_elems") || supplied.contains_key("elem_count_histogram"))
        && element("most_common_elems", col.ty).is_none()
    {
        warnings.push(
            SqlError::new(
                "01000",
                format!(
                    "could not determine element type of column \"{}\"",
                    col.name
                ),
            )
            .detail("Cannot set STATISTIC_KIND_MCELEM or STATISTIC_KIND_DECHIST."),
        );
        for name in [
            "most_common_elems",
            "most_common_elem_freqs",
            "elem_count_histogram",
        ] {
            supplied.remove(name);
        }
    }
    if (supplied.contains_key("range_length_histogram")
        || supplied.contains_key("range_bounds_histogram"))
        && element("range_bounds_histogram", col.ty).is_none()
    {
        warnings.push(invalid(format!("column \"{}\" is not a range type",col.name)).detail("Cannot set STATISTIC_KIND_RANGE_LENGTH_HISTOGRAM or STATISTIC_KIND_BOUNDS_HISTOGRAM."));
        for name in [
            "range_length_histogram",
            "range_empty_frac",
            "range_bounds_histogram",
        ] {
            supplied.remove(name);
        }
    }
    for (name, pair) in [
        ("most_common_vals", Some("most_common_freqs")),
        ("histogram_bounds", None),
        ("most_common_elems", Some("most_common_elem_freqs")),
        ("range_bounds_histogram", None),
        ("range_length_histogram", Some("range_empty_frac")),
    ] {
        let Some(Value::Text(text)) = supplied.remove(name) else {
            continue;
        };
        let e = element(name, col.ty)
            .ok_or_else(|| SqlError::new("0A000", "unsupported statistics array type"))?;
        let converted = array::input(&text, e, false, context).and_then(|a| {
            if a.dimensions.len()!=1{return Err(invalid(format!("\"{name}\" must be a one-dimensional array")));}
            if a.values.contains(&Value::Null){return Err(invalid(format!("\"{name}\" array must not contain null values")));}
            if matches!(name, "most_common_vals" | "histogram_bounds") {
                check(&a.values, warnings)?;
            }
            let count = match supplied.get("most_common_freqs"){Some(Value::Array(b))=>Some(b.values.len()),_=>None};
            if name=="most_common_vals" && count!=Some(a.values.len()){
                return Err(invalid("could not parse \"most_common_vals\": incorrect number of elements (same as \"most_common_freqs\" required)".into()));
            }
            Ok(a)
        });
        match converted {
            Ok(a) => {
                supplied.insert(name.into(), Value::Array(Box::new(a)));
            }
            Err(e) if e.code.starts_with("22") => {
                warnings.push(e);
                if let Some(p) = pair {
                    supplied.remove(p);
                }
            }
            Err(e) => return Err(e),
        }
    }
    for (i, (name, _)) in FIELDS.iter().enumerate() {
        if let Some(value) = supplied.remove(*name) {
            old[i] = value;
        }
    }
    if !supplied.is_empty() {
        return Err(SqlError::new("0A000", "unsupported column statistic"));
    }
    Ok(())
}
