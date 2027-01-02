use super::*;
use crate::sql::parser::NumericKey;

// PostgreSQL's default INDEX_MAX_KEYS bounds primary-key attributes too.
const MAX_KEY_COLUMNS: usize = 32;

impl Catalog {
    pub(in super::super) fn validate_deferred_keys(&self) -> Result<()> {
        for table in self.tables.values() {
            if let Some(pk) = table.primary_key.as_ref().filter(|key| key.deferred) {
                pk.validate(table)?;
            }
        }
        Ok(())
    }

    pub(in super::super) fn primary_key_name(
        &self,
        table: &RelationName,
        requested: Option<&str>,
    ) -> Result<String> {
        if let Some(name) = requested {
            return Ok(name.into());
        }
        let mut used = self
            .relation_oids
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        for table in self.tables.values() {
            used.extend(table.checks.keys().map(String::as_str));
            used.extend(table.foreign_keys.iter().map(|fk| fk.name.as_str()));
            if let Some(names) = &table.not_null_names {
                used.extend(names.values().map(String::as_str));
            }
            if let Some(key) = &table.primary_key {
                used.insert(&key.name);
            }
        }
        for attempt in 0..=used.len() {
            let suffix = if attempt == 0 {
                "_pkey".into()
            } else {
                format!("_pkey{attempt}")
            };
            let prefix = clip_identifier(&table.name, 63 - suffix.len());
            let candidate = format!("{prefix}{suffix}");
            if !used.contains(candidate.as_str()) {
                return Ok(candidate);
            }
        }
        Err(limit("primary key name search exhausted"))
    }
}

pub(super) fn drop(
    catalog: &mut Catalog,
    name: RelationName,
    constraint: String,
    context: EvaluationContext,
) -> Result<Output> {
    require_writable_with_path(&name, context.search_path, "table")?;
    let target = table(catalog, &name)?;
    if let Some(position) = target
        .foreign_keys
        .iter()
        .position(|fk| fk.name == constraint)
    {
        catalog
            .tables
            .get_mut(&name.name)
            .expect("resolved table")
            .foreign_keys
            .remove(position);
        catalog.refresh_constraints(&name.name)?;
        return Ok(Output::command("ALTER TABLE"));
    }
    if target
        .primary_key
        .as_ref()
        .is_none_or(|key| key.name != constraint)
    {
        if target.checks.contains_key(&constraint)
            || target
                .not_null_names
                .as_ref()
                .is_some_and(|names| names.values().any(|name| name == &constraint))
        {
            return Err(SqlError::new(
                "0A000",
                "dropping this constraint kind is not supported",
            ));
        }
        return Err(SqlError::new(
            "42704",
            format!(
                "constraint \"{constraint}\" of relation \"{}\" does not exist",
                name.name
            ),
        ));
    }
    catalog.require_no_view_dependents(&constraint)?;
    foreign_key::require_unreferenced(catalog, &constraint, &BTreeSet::new())?;
    let mut proposed = catalog.clone();
    proposed
        .tables
        .get_mut(&name.name)
        .expect("resolved table")
        .primary_key = None;
    proposed
        .tables
        .get_mut(&name.name)
        .expect("resolved table")
        .forget_replica_index(&constraint);
    if let Some(oid) = proposed.relation_oids.remove(&constraint) {
        proposed.relation_comments.remove(&oid);
        proposed.relation_estimates.remove(&oid);
        proposed.index_nodes.remove(&oid);
    }
    proposed.description_catalog.take();
    proposed.refresh_constraints(&name.name)?;
    // Rebind against the proposed catalog so only actual grouping dependencies block DROP.
    let oid = catalog.relation_identity(&name)?.oid;
    for (view, bytes) in catalog.views.iter().chain(&catalog.materializations) {
        let stored = view_query::StoredQuery::decode(bytes.as_bytes())?;
        if stored.depends_on(oid) {
            if let Err(error) = stored.prepare(&proposed, BindingContext::default()) {
                if error.code != "42803" {
                    return Err(error);
                }
                let object = format!("constraint {constraint} on table {}", name.name);
                return Err(SqlError::new(
                    "2BP01",
                    format!("cannot drop {object} because other objects depend on it"),
                )
                .detail(format!("view {view} depends on {object}"))
                .hint("Use DROP ... CASCADE to drop the dependent objects too."));
            }
        }
    }
    proposed.validate()?;
    *catalog = proposed;
    Ok(Output::command("ALTER TABLE"))
}

pub(super) fn add(
    catalog: &mut Catalog,
    name: RelationName,
    constraint: Option<String>,
    columns: Vec<String>,
    context: EvaluationContext,
) -> Result<Output> {
    require_writable_with_path(&name, context.search_path, "table")?;
    if catalog.partitions.range_offsets.contains_key(&name.name) {
        return Err(SqlError::new(
            "0A000",
            "primary keys on partition expressions are unsupported",
        ));
    }
    if let Some(keys) = catalog.range_keys.get(&name.name) {
        if keys.iter().any(|key| !columns.contains(key)) {
            return Err(SqlError::new(
                "0A000",
                "unique constraint on partitioned table must include all partitioning columns",
            ));
        }
    }
    let constraint = catalog.primary_key_name(&name, constraint.as_deref())?;
    let mut target = table(catalog, &name)?.clone();
    if target.columns.iter().enumerate().any(|(i, c)| {
        columns.contains(&c.name) && matches!(target.generation(i), Some(Generation::Virtual(_)))
    }) {
        return Err(SqlError::new(
            "0A000",
            "virtual primary keys are unsupported",
        ));
    }
    if target.primary_key.is_some() {
        return Err(SqlError::new(
            "42P16",
            format!(
                "multiple primary keys for table \"{}\" are not allowed",
                name.name
            ),
        ));
    }
    if catalog.relation_oids.contains_key(&constraint) {
        return Err(SqlError::new(
            "42P07",
            format!("relation \"{constraint}\" already exists"),
        ));
    }
    if target.checks.contains_key(&constraint)
        || target.foreign_keys.iter().any(|fk| fk.name == constraint)
        || target
            .not_null_names
            .as_ref()
            .is_some_and(|names| names.values().any(|name| name == &constraint))
    {
        return Err(SqlError::new(
            "42710",
            format!(
                "constraint \"{constraint}\" for relation \"{}\" already exists",
                name.name
            ),
        ));
    }
    let indexes = columns
        .iter()
        .map(|column| {
            target
                .columns
                .iter()
                .position(|item| &item.name == column)
                .ok_or_else(|| {
                    SqlError::new("42703", format!("column \"{column}\" does not exist"))
                })
        })
        .collect::<Result<Vec<_>>>()?;
    let mut keys = Keys::new(indexes.clone(), target.columns.len())?;
    keys.describe(&constraint, &target);
    for index in &indexes {
        super::super::array_cast::require_concrete(target.columns[*index].ty)?;
        if target.columns[*index].ty == Type::Json {
            return Err(SqlError::new(
                "42704",
                "data type json has no default operator class for access method btree",
            ));
        }
    }
    for row in &target.rows {
        keys.insert(row)
            .map_err(|e| index::build_error(e, &constraint))?;
    }
    let mut names = target.not_null_names.clone().unwrap_or_default();
    let mut used = target
        .checks
        .keys()
        .cloned()
        .chain(names.values().cloned())
        .chain(target.foreign_keys.iter().map(|fk| fk.name.clone()))
        .collect::<BTreeSet<_>>();
    used.insert(constraint.clone());
    for index in &indexes {
        if target.not_null.insert(*index) {
            let chosen = not_null::choose(
                &name.name,
                &target.columns[*index].name,
                None,
                &mut BTreeSet::new(),
                &mut used,
                &names,
            )?;
            names.insert(*index, chosen);
        }
    }
    target.not_null_format = Some(1);
    target.not_null_names = Some(names);
    let key = Definition {
        deferred: false,
        include: vec![],
        name: constraint.clone(),
        columns: indexes,
    };
    key.validate(&target)?;
    target.primary_key = Some(key);
    let mut proposed = catalog.clone();
    let oid = proposed.reserve_relation_oid()?;
    proposed.relation_oids.insert(constraint, oid);
    proposed.tables.insert(name.name.clone(), target);
    proposed.refresh_constraints(&name.name)?;
    proposed.validate()?;
    *catalog = proposed;
    Ok(Output::command("ALTER TABLE"))
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub(super) name: String,
    pub(super) columns: Vec<usize>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) deferred: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) include: Vec<usize>,
}

impl Definition {
    pub(super) fn bytes(&self) -> usize {
        self.name.len()
            + (self.columns.len() + self.include.len()) * std::mem::size_of::<usize>()
            + 64
    }

    pub(super) fn validate(&self, table: &Table) -> Result<()> {
        if self.columns.len() + self.include.len() > 32
            || self.include.iter().any(|&i| i >= table.columns.len())
            || self.name.is_empty()
            || self.name.len() > 63
            || self.name.contains('\0')
            || table.checks.contains_key(&self.name)
            || table
                .not_null_names
                .as_ref()
                .is_some_and(|names| names.values().any(|name| name == &self.name))
        {
            return Err(limit("invalid stored primary key name"));
        }
        let mut keys = Keys::primary(self, table)?;
        for index in &self.columns {
            super::super::array_cast::require_concrete(table.columns[*index].ty)?;
            if table.columns[*index].ty == Type::Json {
                return Err(limit(
                    "stored primary key has no supported equality operator",
                ));
            }
            if !table.not_null.contains(index) {
                return Err(limit("primary key column is not marked NOT NULL"));
            }
        }
        for row in &table.rows {
            keys.insert(row)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(super) enum Expression {
    Column,
    Lower,
    Upper,
    Md5,
    Date,
    Numeric(NumericKey),
    Concat(usize, crate::sql::parser::ConcatForm),
    Coalesce(i32),
}

pub(super) struct Keys {
    constraint: Option<(String, String)>,
    pub(super) exclusion: bool,
    columns: Vec<(usize, Expression)>,
    values: BTreeSet<Vec<Value>>,
    bytes: usize,
    nulls: Nulls,
}

enum Nulls {
    Reject,
    Distinct,
    Equal,
}

impl Keys {
    pub(super) fn primary(definition: &Definition, table: &Table) -> Result<Self> {
        let mut keys = Self::new(definition.columns.clone(), table.columns.len())?;
        keys.describe(&definition.name, table);
        Ok(keys)
    }

    pub(super) fn describe(&mut self, name: &str, table: &Table) {
        let columns = self
            .columns
            .iter()
            .map(|(i, expression)| match expression {
                Expression::Concat(right, form) => {
                    index_definition::concat_call(*form, table, *i, *right)
                }
                Expression::Numeric(NumericKey::TextC) => format!(
                    "({}::text)",
                    crate::sql::regclass::quote(&table.columns[*i].name)
                ),
                Expression::Numeric(NumericKey::Divide(n)) => format!(
                    "({n} / {})",
                    crate::sql::regclass::quote(&table.columns[*i].name)
                ),
                Expression::Numeric(NumericKey::Abs) => format!(
                    "abs({})",
                    crate::sql::regclass::quote(&table.columns[*i].name)
                ),
                Expression::Upper => index_definition::text_call("upper", &table.columns[*i]).sql,
                Expression::Lower => index_definition::text_call("lower", &table.columns[*i]).sql,
                _ => table.columns[*i].name.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        self.constraint = Some((name.to_owned(), columns));
    }

    pub(super) fn new(columns: Vec<usize>, width: usize) -> Result<Self> {
        Self::with_nulls(columns, width, Nulls::Reject)
    }

    pub(super) fn unique(
        columns: Vec<usize>,
        width: usize,
        nulls_not_distinct: bool,
    ) -> Result<Self> {
        Self::with_nulls(
            columns,
            width,
            if nulls_not_distinct {
                Nulls::Equal
            } else {
                Nulls::Distinct
            },
        )
    }

    fn with_nulls(columns: Vec<usize>, width: usize, nulls: Nulls) -> Result<Self> {
        if columns.is_empty() || columns.len() > MAX_KEY_COLUMNS {
            return Err(limit("primary key column limit exceeded"));
        }
        let mut used = BTreeSet::new();
        for index in &columns {
            if *index >= width {
                return Err(SqlError::new("42703", "primary key column does not exist"));
            }
            if !used.insert(*index) && matches!(nulls, Nulls::Reject) {
                return Err(SqlError::new("42701", "primary key column appears twice"));
            }
        }
        Ok(Self {
            constraint: None,
            exclusion: false,
            columns: columns
                .into_iter()
                .map(|i| (i, Expression::Column))
                .collect(),
            values: BTreeSet::new(),
            bytes: 0,
            nulls,
        })
    }

    pub(super) fn set_expression(
        &mut self,
        positions: &[usize],
        schema: &[Column],
        expression: Expression,
    ) -> Result<()> {
        if positions.is_empty() || positions.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(limit("invalid index expression positions"));
        }
        for position in positions {
            let (index, current) = self
                .columns
                .get_mut(*position)
                .ok_or_else(|| limit("invalid index expression position"))?;
            if !matches!(current, Expression::Column) {
                return Err(limit("overlapping index expressions"));
            }
            if matches!(expression, Expression::Numeric(NumericKey::Constant(_)))
                && *index == schema.len()
            {
                *current = expression;
                continue;
            }
            let ty = schema
                .get(*index)
                .ok_or_else(|| limit("invalid expression slot"))?
                .ty;
            match (expression, ty) {
                (Expression::Numeric(NumericKey::Abs), Type::Float8 | Type::Int4)
                | (
                    Expression::Numeric(
                        NumericKey::Add(_) | NumericKey::TextC | NumericKey::Divide(_),
                    ),
                    Type::Int4,
                ) => {}
                (Expression::Numeric(_), _) => {
                    return Err(SqlError::new(
                        "0A000",
                        "numeric expression requires abs(float8), abs(int4) or int4 plus a constant",
                    ));
                }
                (Expression::Concat(right, _), Type::Text)
                    if schema.get(right).is_some_and(|col| col.ty == Type::Text) => {}
                (Expression::Coalesce(_), Type::Int4 | Type::Int8) => (),
                (Expression::Coalesce(_), _) => {
                    return Err(SqlError::new(
                        "0A000",
                        "COALESCE index keys require an int4 or int8 column",
                    ));
                }
                (Expression::Date, Type::Timestamp(_))
                | (
                    Expression::Md5 | Expression::Lower | Expression::Upper,
                    Type::Text | Type::Varchar(_),
                ) => (),
                (Expression::Date, Type::Timestamptz(_)) => {
                    return Err(SqlError::new(
                        "42P17",
                        "index expressions require immutable functions",
                    ));
                }
                (Expression::Date, _) => {
                    return Err(SqlError::new(
                        "0A000",
                        "date index keys require timestamp without time zone",
                    ));
                }
                _ => {
                    return Err(SqlError::new(
                        "42883",
                        "index function requires text or varchar",
                    ));
                }
            }
            *current = expression;
        }
        Ok(())
    }

    pub(super) fn insert(&mut self, row: &[Value]) -> Result<()> {
        let mut retained = self.bytes;
        self.insert_budgeted(row, &mut retained)
    }

    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(super) fn insert_budgeted(&mut self, row: &[Value], retained: &mut usize) -> Result<()> {
        self.modify(row, retained, true)
    }

    pub(super) fn remove(&mut self, row: &[Value], retained: &mut usize) -> Result<()> {
        self.modify(row, retained, false)
    }

    fn modify(&mut self, row: &[Value], retained: &mut usize, inserting: bool) -> Result<()> {
        let mut bytes = 64usize;
        let mut has_null = false;
        for (index, expression) in &self.columns {
            if matches!(expression, Expression::Numeric(NumericKey::Constant(_))) {
                bytes += Value::Integer(0).bytes();
                continue;
            }
            let value = row
                .get(*index)
                .ok_or_else(|| limit("invalid primary key row width"))?;
            if *value == Value::Null && !matches!(expression, Expression::Coalesce(_)) {
                if matches!(self.nulls, Nulls::Reject) {
                    return Err(SqlError::new("23502", "null value in primary key"));
                }
                has_null = true;
            }
            let charge = match (expression, value) {
                (Expression::Numeric(NumericKey::TextC), Value::Integer(n)) => {
                    Value::Text(n.to_string()).bytes()
                }
                (Expression::Numeric(NumericKey::Divide(numerator)), Value::Integer(n)) => {
                    if *n == 0 {
                        return Err(SqlError::new("22012", "division by zero"));
                    }
                    i32::try_from(*n)
                        .ok()
                        .and_then(|v| numerator.checked_div(v))
                        .ok_or_else(|| SqlError::new("22003", "integer out of range"))?;
                    value.bytes()
                }
                (Expression::Numeric(NumericKey::Add(delta)), Value::Integer(n)) => {
                    if i32::try_from(*n)
                        .ok()
                        .and_then(|v| v.checked_add(*delta))
                        .is_none()
                    {
                        return Err(SqlError::new("22003", "integer out of range"));
                    }
                    value.bytes()
                }
                (Expression::Numeric(NumericKey::Abs), Value::Integer(n)) => {
                    i32::try_from(*n)
                        .ok()
                        .and_then(i32::checked_abs)
                        .ok_or_else(|| SqlError::new("22003", "integer out of range"))?;
                    value.bytes()
                }
                (Expression::Numeric(NumericKey::Abs), Value::Float8(_))
                | (Expression::Column, _)
                | (Expression::Coalesce(_), Value::Integer(_))
                | (Expression::Date, Value::Timestamp(_))
                | (_, Value::Null)
                | (Expression::Lower | Expression::Upper, Value::Text(_)) => value.bytes(),
                // PostgreSQL md5(text) returns 32 lowercase hexadecimal bytes.
                (Expression::Md5, Value::Text(text)) => value.bytes() - text.len() + 32,
                (Expression::Concat(right, _), Value::Text(_)) => match row.get(*right) {
                    Some(Value::Text(text)) => value.bytes() + text.len(),
                    Some(Value::Null) => {
                        has_null = true;
                        Value::Null.bytes()
                    }
                    _ => return Err(limit("invalid concatenation input")),
                },
                _ => return Err(limit("invalid stored index expression input")),
            };
            bytes = bytes
                .checked_add(charge)
                .ok_or_else(|| limit("primary key memory limit exceeded"))?;
        }
        if has_null && matches!(self.nulls, Nulls::Distinct) {
            return Ok(());
        }
        let key = self
            .columns
            .iter()
            .map(|(index, expression)| {
                if let Expression::Numeric(NumericKey::Constant(n)) = expression {
                    return Value::Integer(i64::from(*n));
                }
                match (expression, &row[*index]) {
                    (Expression::Numeric(NumericKey::TextC), Value::Integer(n)) => {
                        Value::Text(n.to_string())
                    }
                    (Expression::Numeric(NumericKey::Divide(numerator)), Value::Integer(n)) => {
                        Value::Integer(i64::from(*numerator) / n)
                    }
                    (Expression::Numeric(NumericKey::Add(delta)), Value::Integer(n)) => {
                        Value::Integer(n + i64::from(*delta))
                    }
                    (Expression::Numeric(NumericKey::Abs), Value::Integer(n)) => {
                        Value::Integer(n.abs())
                    }
                    (Expression::Numeric(NumericKey::Abs), Value::Float8(n)) => {
                        Value::Float8(crate::sql::float8::Float8::new(n.get().abs()))
                    }
                    (Expression::Coalesce(fallback), Value::Null) => {
                        Value::Integer(i64::from(*fallback))
                    }
                    (Expression::Date, Value::Timestamp(t)) => {
                        Value::Date(crate::sql::date::from_timestamp(*t))
                    }
                    (Expression::Concat(right, _), Value::Text(text)) => {
                        if let Value::Text(other) = &row[*right] {
                            Value::Text(format!("{text}{other}"))
                        } else {
                            Value::Null
                        }
                    }
                    (Expression::Upper, Value::Text(text)) => {
                        Value::Text(text.to_ascii_uppercase())
                    }
                    (Expression::Lower, Value::Text(text)) => {
                        Value::Text(text.to_ascii_lowercase())
                    }
                    (Expression::Md5, Value::Text(text)) => {
                        Value::Text(super::super::functions::md5_hex(text.as_bytes()))
                    }
                    (_, value) => value.clone(),
                }
            })
            .collect::<Vec<_>>();
        if !inserting {
            if !self.values.remove(&key) {
                return Err(limit("missing original index key"));
            }
            self.bytes -= bytes;
            *retained -= bytes;
            return Ok(());
        }
        let retained_total = retained
            .checked_add(bytes)
            .filter(|total| *total <= MAX_BYTES)
            .ok_or_else(|| limit("combined index key memory limit exceeded"))?;
        let total = self
            .bytes
            .checked_add(bytes)
            .filter(|bytes| *bytes <= MAX_BYTES)
            .ok_or_else(|| limit("primary key memory limit exceeded"))?;
        if self.values.contains(&key) {
            if let Some((name, columns)) = &self.constraint {
                let values = key
                    .iter()
                    .map(|v| {
                        v.wire_with_context(EvaluationContext::default())
                            .unwrap_or_else(|| "null".into())
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                if self.exclusion {
                    return Err(SqlError::new("23P01",format!("conflicting key value violates exclusion constraint \"{name}\"")).detail(format!("Key ({columns})=({values}) conflicts with existing key ({columns})=({values}).")));
                }
                return Err(SqlError::new(
                    "23505",
                    format!("duplicate key value violates unique constraint \"{name}\""),
                )
                .detail(format!("Key ({columns})=({values}) already exists.")));
            }
            return Err(SqlError::new("23505", "duplicate primary key"));
        }
        if self.values.len() >= MAX_TABLE_ROWS {
            return Err(limit("primary key row limit exceeded"));
        }
        self.values.insert(key);
        self.bytes = total;
        *retained = retained_total;
        Ok(())
    }
}

#[test]
fn md5_retains_hex_text_and_charges_the_result() {
    let mut keys = Keys::unique(vec![0], 1, true).unwrap();
    let column = Column {
        name: "url".into(),
        qualifier: None,
        ty: Type::Text,
    };
    keys.set_expression(&[0], &[column], Expression::Md5)
        .unwrap();
    let expected = Value::Text("07117fe4a1ebd544965dc19573183da2".into());
    let charge = 64 + expected.bytes();
    let mut retained = MAX_BYTES - charge + 1;
    let row = [Value::Text("café".into())];
    assert_eq!(
        keys.insert_budgeted(&row, &mut retained).unwrap_err().code,
        "54000"
    );
    assert!(keys.values.is_empty());
    retained -= 1;
    keys.insert_budgeted(&row, &mut retained).unwrap();
    assert_eq!(retained, MAX_BYTES);
    assert!(keys.values.contains(&vec![expected]));
    keys.insert(&[Value::Text("x".repeat(4096))]).unwrap();
    assert_eq!(keys.bytes(), charge * 2);
    keys.insert(&[Value::Null]).unwrap();
    assert!(keys.values.contains(&vec![Value::Null]));
}

#[test]
fn composite_keys_distinguish_components_and_preserve_state_on_failure() {
    let mut keys = Keys::new(vec![0, 1], 2).unwrap();
    keys.insert(&[Value::Integer(1), Value::Integer(1)])
        .unwrap();
    keys.insert(&[Value::Integer(1), Value::Integer(2)])
        .unwrap();
    let bytes = keys.bytes;
    assert_eq!(
        keys.insert(&[Value::Integer(1), Value::Integer(1)])
            .unwrap_err()
            .code,
        "23505"
    );
    assert_eq!(
        keys.insert(&[Value::Null, Value::Integer(3)])
            .unwrap_err()
            .code,
        "23502"
    );
    assert_eq!(keys.bytes, bytes);
    assert_eq!(keys.values.len(), 2);
}

#[test]
fn key_columns_and_retained_work_are_bounded() {
    assert_eq!(
        Keys::new((0..33).collect(), 33).err().unwrap().code,
        "54000"
    );
    assert_eq!(Keys::new(vec![0, 0], 1).err().unwrap().code, "42701");
    assert_eq!(Keys::new(vec![1], 1).err().unwrap().code, "42703");
    let mut keys = Keys::new(vec![0], 1).unwrap();
    for value in 0..MAX_TABLE_ROWS {
        keys.insert(&[Value::Integer(value as i64)]).unwrap();
    }
    assert_eq!(
        keys.insert(&[Value::Integer(MAX_TABLE_ROWS as i64)])
            .unwrap_err()
            .code,
        "54000"
    );
    assert_eq!(keys.values.len(), MAX_TABLE_ROWS);
}

#[test]
fn typed_equality_matches_numeric_scale_nan_and_signed_zero() {
    use crate::sql::{float8::Float8, numeric};
    for (first, duplicate) in [
        (
            Value::Numeric(numeric::input("1.0").unwrap()),
            Value::Numeric(numeric::input("1.00").unwrap()),
        ),
        (
            Value::Float8(Float8::new(-0.0)),
            Value::Float8(Float8::new(0.0)),
        ),
        (
            Value::Float8(Float8::new(f64::NAN)),
            Value::Float8(Float8::from_bits(0x7ff8000000000001)),
        ),
    ] {
        let mut keys = Keys::new(vec![0], 1).unwrap();
        keys.insert(&[first]).unwrap();
        assert_eq!(keys.insert(&[duplicate]).unwrap_err().code, "23505");
        assert_eq!(keys.values.len(), 1);
    }
}

#[test]
fn oversized_key_does_not_change_retained_state() {
    let mut keys = Keys::new(vec![0], 1).unwrap();
    assert_eq!(
        keys.insert(&[Value::Text("x".repeat(MAX_BYTES))])
            .unwrap_err()
            .code,
        "54000"
    );
    assert!(keys.values.is_empty());
    assert_eq!(keys.bytes, 0);
    keys.insert(&[Value::Text("small".into())]).unwrap();
}

#[test]
fn stored_keys_enforce_prepared_writes_and_reject_invalid_recovery() {
    fn run(sql: &str, catalog: &mut Catalog) -> Result<Output> {
        execute(crate::sql::parser::parse(sql)?, catalog)
    }
    let mut catalog = Catalog::default();
    run("CREATE TABLE keyed (id int NOT NULL)", &mut catalog).unwrap();
    run("INSERT INTO keyed VALUES (1)", &mut catalog).unwrap();
    let definition = Definition {
        deferred: false,
        include: vec![],
        name: "keyed_pkey".into(),
        columns: vec![0],
    };
    catalog.tables.get_mut("keyed").unwrap().primary_key = Some(definition.clone());
    let index_oid = catalog.reserve_relation_oid().unwrap();
    catalog.relation_oids.insert("keyed_pkey".into(), index_oid);
    catalog.refresh_constraints("keyed").unwrap();
    catalog.validate().unwrap();
    assert_eq!(
        run("INSERT INTO keyed VALUES (2),(1)", &mut catalog)
            .err()
            .unwrap()
            .code,
        "23505"
    );
    assert_eq!(catalog.tables["keyed"].rows.len(), 1);
    let encoded = serde_json::to_vec(&catalog).unwrap();
    let mut restored: Catalog = serde_json::from_slice(&encoded).unwrap();
    restored.validate().unwrap();
    let copy = prepare_insert(
        RelationName::new(None, "keyed".into()),
        None,
        vec![],
        &restored,
        &[],
    )
    .unwrap()
    .with_copy_rows(
        vec![vec![Some("2".into())], vec![Some("2".into())]],
        &restored,
    )
    .unwrap();
    assert_eq!(
        copy.execute_with_context(&mut restored, &[], EvaluationContext::default())
            .err()
            .unwrap()
            .code,
        "23505"
    );
    assert_eq!(restored.tables["keyed"].rows.len(), 1);
    assert_eq!(
        run("INSERT INTO keyed VALUES (1)", &mut restored)
            .err()
            .unwrap()
            .code,
        "23505"
    );
    restored.tables.get_mut("keyed").unwrap().primary_key = None;
    restored.relation_oids.remove("keyed_pkey");
    restored.refresh_constraints("keyed").unwrap();
    run("INSERT INTO keyed VALUES (1)", &mut restored).unwrap();
    restored.validate().unwrap();
    restored.tables.get_mut("keyed").unwrap().primary_key = Some(definition);
    restored
        .relation_oids
        .insert("keyed_pkey".into(), index_oid);
    restored.refresh_constraints("keyed").unwrap();
    assert_eq!(restored.validate().unwrap_err().code, "23505");
    let key = restored
        .tables
        .get_mut("keyed")
        .unwrap()
        .primary_key
        .as_mut()
        .unwrap();
    key.columns = vec![1];
    assert!(restored.validate().is_err());
}

#[test]
fn json_operator_class_error_precedes_row_validation() {
    for values in ["('1'),('1')", "(NULL)"] {
        let mut catalog = Catalog::default();
        crate::sql::run("CREATE TABLE keyed (id json)", &mut catalog).unwrap();
        crate::sql::run(&format!("INSERT INTO keyed VALUES {values}"), &mut catalog).unwrap();
        let before = serde_json::to_value(&catalog).unwrap();
        assert_eq!(
            crate::sql::run("ALTER TABLE keyed ADD PRIMARY KEY (id)", &mut catalog)
                .err()
                .unwrap()
                .code,
            "42704"
        );
        assert_eq!(serde_json::to_value(&catalog).unwrap(), before);
    }
}

#[test]
fn recovery_rejects_json_key_even_without_rows() {
    let mut catalog = Catalog::default();
    execute(
        crate::sql::parser::parse("CREATE TABLE keyed (id json NOT NULL)").unwrap(),
        &mut catalog,
    )
    .unwrap();
    catalog.tables.get_mut("keyed").unwrap().primary_key = Some(Definition {
        deferred: false,
        include: vec![],
        name: "keyed_pkey".into(),
        columns: vec![0],
    });
    let oid = catalog.reserve_relation_oid().unwrap();
    catalog.relation_oids.insert("keyed_pkey".into(), oid);
    catalog.refresh_constraints("keyed").unwrap();
    let encoded = serde_json::to_vec(&catalog).unwrap();
    let restored: Catalog = serde_json::from_slice(&encoded).unwrap();
    assert!(restored.validate().is_err());
}

#[test]
fn delta_retains_keys_when_rows_are_shared() {
    let mut before = Catalog::default();
    execute(
        crate::sql::parser::parse("CREATE TABLE keyed (id int NOT NULL)").unwrap(),
        &mut before,
    )
    .unwrap();
    execute(
        crate::sql::parser::parse("INSERT INTO keyed VALUES (1)").unwrap(),
        &mut before,
    )
    .unwrap();
    let mut after = before.clone();
    after.tables.get_mut("keyed").unwrap().primary_key = Some(Definition {
        deferred: false,
        include: vec![],
        name: "keyed_pkey".into(),
        columns: vec![0],
    });
    let oid = after.reserve_relation_oid().unwrap();
    after.relation_oids.insert("keyed_pkey".into(), oid);
    after.refresh_constraints("keyed").unwrap();
    let delta = after.delta_from(&before, 7);
    let decoded: delta::CatalogDelta =
        serde_json::from_slice(&serde_json::to_vec(&delta).unwrap()).unwrap();
    let recovered = decoded.apply(&before).unwrap();
    recovered.validate().unwrap();
    assert_eq!(
        recovered
            .relation_identity(&RelationName::new(None, "keyed_pkey".into()))
            .unwrap()
            .kind,
        relation_identity::RelationKind::Index
    );
    let Statement::Select(query) = crate::sql::parser::parse("SELECT id FROM keyed").unwrap()
    else {
        panic!()
    };
    let snapshot = recovered.snapshot_for_select(&query, usize::MAX).unwrap();
    snapshot.catalog().validate().unwrap();
    assert_eq!(
        serde_json::to_vec(&recovered).unwrap(),
        serde_json::to_vec(&after).unwrap()
    );
}
