use super::bind::{self, Bound, Column, Kind};
use super::parser::{Expr, Item, Select, Source, Statement};
use super::types::*;
use std::collections::{BTreeMap, BTreeSet};

const MAX_ROWS: usize = 10000;
const MAX_BYTES: usize = 32 * 1024 * 1024;
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    tables: BTreeMap<String, Table>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    columns: Vec<Column>,
    rows: Vec<Vec<Value>>,
}

impl Catalog {
    pub fn validate(&self) -> Result<()> {
        if self.tables.len() > 128 {
            return Err(limit("too many stored tables"));
        }
        let mut bytes = 0;
        for (name, table) in &self.tables {
            if name.is_empty()
                || name.contains('\0')
                || table.columns.is_empty()
                || table.columns.len() > 64
                || table.rows.len() > MAX_ROWS
            {
                return Err(limit("invalid stored table shape"));
            }
            let mut names = BTreeSet::new();
            for column in &table.columns {
                if column.name.is_empty()
                    || column.name.contains('\0')
                    || !names.insert(&column.name)
                    || column.ty == Type::Unknown
                    || column.qualifier.as_ref() != Some(name)
                {
                    return Err(limit("invalid stored column"));
                }
            }
            for row in &table.rows {
                if row.len() != table.columns.len() {
                    return Err(limit("invalid stored row width"));
                }
                for (value, column) in row.iter().zip(&table.columns) {
                    let valid = match (value, column.ty) {
                        (Value::Null, _)
                        | (Value::Bool(_), Type::Bool)
                        | (Value::Integer(_), Type::Int8) => true,
                        (Value::Integer(n), Type::Int4) => i32::try_from(*n).is_ok(),
                        (Value::Text(text), Type::Text) => !text.contains('\0'),
                        _ => false,
                    };
                    if !valid {
                        return Err(limit("stored value does not match column type"));
                    }
                    bytes += value.bytes();
                    if bytes > MAX_BYTES {
                        return Err(limit("stored catalog exceeds memory budget"));
                    }
                }
            }
        }
        Ok(())
    }
}
pub struct Output {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
    pub tag: String,
}
impl Output {
    pub(super) fn command(tag: impl Into<String>) -> Self {
        Self {
            columns: vec![],
            rows: vec![],
            tag: tag.into(),
        }
    }
}
fn limit(message: &str) -> SqlError {
    SqlError::new("54000", message)
}
fn table<'a>(catalog: &'a Catalog, name: &str) -> Result<&'a Table> {
    catalog
        .tables
        .get(name)
        .ok_or_else(|| SqlError::new("42P01", format!("relation \"{name}\" does not exist")))
}
fn text_argument(expr: &Expr) -> Result<Option<String>> {
    let bound = bind::bind(expr, &[])?;
    if ![Type::Text, Type::Unknown].contains(&bound.ty) {
        return Err(SqlError::new("42883", "function requires text arguments"));
    }
    match bind::evaluate(&bound, &[])? {
        Value::Text(text) => Ok(Some(text)),
        Value::Null => Ok(None),
        _ => unreachable!("text argument bound above"),
    }
}

pub fn execute(statement: Statement, catalog: &mut Catalog) -> Result<Output> {
    match statement {
        Statement::Begin | Statement::Commit | Statement::Rollback => Err(SqlError::new(
            "0A000",
            "transaction control requires a session",
        )),
        Statement::Empty => Ok(Output::command("")),
        Statement::Create(name, definitions) => {
            if name.is_empty() || definitions.iter().any(|(n, _)| n.is_empty()) {
                return Err(SqlError::new(
                    "42602",
                    "empty identifiers are not supported",
                ));
            }
            if catalog.tables.contains_key(&name) {
                return Err(SqlError::new(
                    "42P07",
                    format!("relation \"{name}\" already exists"),
                ));
            }
            if definitions.len() > 64 || catalog.tables.len() >= 128 {
                return Err(limit("catalog capacity exceeded"));
            }
            let mut names = BTreeSet::new();
            let mut columns = Vec::new();
            for (column, ty) in definitions {
                if !names.insert(column.clone()) {
                    return Err(SqlError::new(
                        "42701",
                        format!("column \"{column}\" specified more than once"),
                    ));
                }
                columns.push(Column {
                    qualifier: Some(name.clone()),
                    name: column,
                    ty,
                });
            }
            catalog.tables.insert(
                name,
                Table {
                    columns,
                    rows: vec![],
                },
            );
            Ok(Output::command("CREATE TABLE"))
        }
        Statement::Drop(name) => {
            table(catalog, &name)?;
            catalog.tables.remove(&name);
            Ok(Output::command("DROP TABLE"))
        }
        Statement::Insert(name, columns, inputs) => {
            let table = table(catalog, &name)?;
            if table.rows.len() + inputs.len() > MAX_ROWS {
                return Err(limit("table row limit exceeded"));
            }
            let columns =
                columns.unwrap_or_else(|| table.columns.iter().map(|c| c.name.clone()).collect());
            let mut indexes = Vec::new();
            for column in columns {
                let index = table
                    .columns
                    .iter()
                    .position(|c| c.name == column)
                    .ok_or_else(|| {
                        SqlError::new("42703", format!("column \"{column}\" does not exist"))
                    })?;
                if indexes.contains(&index) {
                    return Err(SqlError::new(
                        "42701",
                        format!("column \"{column}\" specified more than once"),
                    ));
                }
                indexes.push(index);
            }
            let mut staged = Vec::new();
            for input in inputs {
                if input.len() != indexes.len() {
                    return Err(SqlError::new(
                        "42601",
                        "INSERT has mismatched target columns and expressions",
                    ));
                }
                let mut row = vec![Value::Null; table.columns.len()];
                for (expr, index) in input.iter().zip(&indexes) {
                    let bound = bind::bind(expr, &[])?;
                    let target = table.columns[*index].ty;
                    if bound.ty != target
                        && bound.ty != Type::Unknown
                        && !matches!(
                            (bound.ty, target),
                            (Type::Int4, Type::Int8) | (Type::Int8, Type::Int4)
                        )
                    {
                        return Err(SqlError::new(
                            "42804",
                            "INSERT expression has incompatible type",
                        ));
                    }
                    row[*index] = bind::evaluate(&bind::coerce(bound, target)?, &[])?;
                }
                staged.push(row);
            }
            let bytes: usize = catalog
                .tables
                .values()
                .flat_map(|t| &t.rows)
                .chain(staged.iter())
                .flatten()
                .map(Value::bytes)
                .sum();
            if bytes > MAX_BYTES {
                return Err(limit("volatile catalog memory limit exceeded"));
            }
            let count = staged.len();
            // Publish only after every row binds and evaluates successfully.
            catalog
                .tables
                .get_mut(&name)
                .expect("table checked above")
                .rows
                .extend(staged);
            Ok(Output::command(format!("INSERT 0 {count}")))
        }
        Statement::Select(select) => select_rows(select, catalog),
    }
}

fn page_count(bound: Option<&Bound>, clause: &str) -> Result<Option<u64>> {
    match bound.map(|bound| bind::evaluate(bound, &[])).transpose()? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Integer(n)) if n >= 0 => Ok(Some(n as u64)),
        Some(Value::Integer(_)) => Err(SqlError::new(
            if clause == "OFFSET" { "2201X" } else { "2201W" },
            format!("{clause} must not be negative"),
        )),
        _ => unreachable!("pagination count bound as int8"),
    }
}

fn select_rows(select: Select, catalog: &Catalog) -> Result<Output> {
    let mut columns = Vec::new();
    let mut rows = vec![vec![]];
    let mut qualifiers = BTreeSet::new();
    for source in select.sources {
        let (source_columns, source_rows) = match source {
            Source::Table(name, alias) => {
                let table = table(catalog, &name)?;
                let qualifier = alias.unwrap_or(name);
                if !qualifiers.insert(qualifier.clone()) {
                    return Err(SqlError::new(
                        "42712",
                        "table name specified more than once",
                    ));
                }
                let columns: Vec<_> = table
                    .columns
                    .iter()
                    .map(|c| Column {
                        qualifier: Some(qualifier.clone()),
                        ..c.clone()
                    })
                    .collect();
                (columns, table.rows.clone())
            }
            Source::Function(name, args) => {
                if name != "pg_input_error_info" || args.len() != 2 {
                    return Err(SqlError::new(
                        "42883",
                        format!("unsupported table function: {name}"),
                    ));
                }
                let failure = match (text_argument(&args[0])?, text_argument(&args[1])?) {
                    (Some(input), Some(datatype)) => {
                        cast(Value::Text(input), Type::Unknown, Type::named(&datatype)?).err()
                    }
                    _ => None,
                };
                let columns = ["message", "detail", "hint", "sql_error_code"]
                    .into_iter()
                    .map(|column| Column {
                        qualifier: Some(name.clone()),
                        name: column.into(),
                        ty: Type::Text,
                    })
                    .collect();
                let row = match failure {
                    Some(error) => vec![
                        Value::Text(error.message),
                        Value::Null,
                        Value::Null,
                        Value::Text(error.code.into()),
                    ],
                    None => vec![Value::Null; 4],
                };
                (columns, vec![row])
            }
        };
        if rows.len().saturating_mul(source_rows.len()) > MAX_ROWS {
            return Err(limit("cross join row limit exceeded"));
        }
        if columns.len() + source_columns.len() > 128 {
            return Err(limit("cross join column limit exceeded"));
        }
        let mut joined = Vec::new();
        let mut bytes = 0;
        for left in rows {
            for right in &source_rows {
                let mut row = left.clone();
                row.extend(right.clone());
                bytes += row.iter().map(Value::bytes).sum::<usize>();
                if bytes > MAX_BYTES {
                    return Err(limit("cross join memory limit exceeded"));
                }
                joined.push(row);
            }
        }
        rows = joined;
        columns.extend(source_columns);
    }
    let filter = select
        .filter
        .as_ref()
        .map(|e| bind::bind(e, &columns).and_then(bind::boolean_expr))
        .transpose()?;
    let mut projections: Vec<Bound> = Vec::new();
    for item in select.items {
        match item {
            Item::Star(qualifier) => {
                let start = projections.len();
                for (index, column) in columns.iter().enumerate().filter(|(_, c)| {
                    qualifier
                        .as_ref()
                        .is_none_or(|q| c.qualifier.as_ref() == Some(q))
                }) {
                    projections.push(Bound {
                        kind: Kind::Column(index),
                        ty: column.ty,
                        label: column.name.clone(),
                    });
                }
                if projections.len() == start {
                    return Err(SqlError::new("42P01", "wildcard has no matching source"));
                }
            }
            Item::Expr(expr, alias) => {
                let mut bound = bind::bind(&expr, &columns)?;
                if bound.ty == Type::Unknown {
                    bound = bind::coerce(bound, Type::Text)?;
                }
                if let Some(alias) = alias {
                    bound.label = alias;
                }
                projections.push(bound);
            }
        }
    }
    if projections.len() > 128 {
        return Err(limit("projection column limit exceeded"));
    }
    let order: Vec<_> = select
        .order
        .iter()
        .map(|(expr, desc)| Ok((bind::bind(expr, &columns)?, *desc)))
        .collect::<Result<_>>()?;
    let mut results = Vec::new();
    let offset = select
        .offset
        .as_ref()
        .map(|e| bind::pagination(e, &columns, "OFFSET"))
        .transpose()?;
    let count = select
        .limit
        .as_ref()
        .map(|e| bind::pagination(e, &columns, "LIMIT"))
        .transpose()?;
    let offset = page_count(offset.as_ref(), "OFFSET")?.unwrap_or(0);
    let count = page_count(count.as_ref(), "LIMIT")?;
    let mut bytes = 0;
    for row in rows {
        if count == Some(0) {
            break;
        }
        if let Some(filter) = &filter {
            if bind::evaluate(filter, &row)? != Value::Bool(true) {
                continue;
            }
        }
        let projected: Vec<_> = projections
            .iter()
            .map(|e| bind::evaluate(e, &row))
            .collect::<Result<_>>()?;
        let keys: Vec<_> = order
            .iter()
            .map(|(e, _)| bind::evaluate(e, &row))
            .collect::<Result<_>>()?;
        bytes += projected
            .iter()
            .chain(&keys)
            .map(Value::bytes)
            .sum::<usize>();
        if bytes > MAX_BYTES {
            return Err(limit("query result memory limit exceeded"));
        }
        results.push((projected, keys));
        if order.is_empty()
            && count.is_some_and(|count| results.len() as u64 >= offset.saturating_add(count))
        {
            break;
        }
    }
    results.sort_by(|(_, a), (_, b)| {
        for ((a, b), (_, descending)) in a.iter().zip(b).zip(&order) {
            let ordering = match (a, b) {
                (Value::Null, Value::Null) => std::cmp::Ordering::Equal,
                (Value::Null, _) => std::cmp::Ordering::Greater,
                (_, Value::Null) => std::cmp::Ordering::Less,
                _ => a.cmp(b),
            };
            let ordering = if *descending {
                ordering.reverse()
            } else {
                ordering
            };
            if !ordering.is_eq() {
                return ordering;
            }
        }
        std::cmp::Ordering::Equal
    });
    // Clamp before converting to usize or adding: SQL int8 counts can exceed row counts.
    let start = offset.min(results.len() as u64) as usize;
    let length = count
        .unwrap_or(u64::MAX)
        .min((results.len() - start) as u64) as usize;
    let output: Vec<_> = results
        .into_iter()
        .skip(start)
        .take(length)
        .map(|(row, _)| row)
        .collect();
    let tag = format!("SELECT {}", output.len());
    Ok(Output {
        columns: projections
            .into_iter()
            .map(|p| Column {
                qualifier: None,
                name: p.label,
                ty: p.ty,
            })
            .collect(),
        rows: output,
        tag,
    })
}
