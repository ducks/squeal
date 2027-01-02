use super::super::{SearchPath, parser::DeleteAction};
use super::*;
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Key<'a> {
    Integer(i64),
    Text(&'a str),
    Enum(&'a crate::sql::enums::EnumValue),
}

impl std::fmt::Display for Key<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Integer(n) => write!(f, "{n}"),
            Self::Text(s) => f.write_str(s),
            Self::Enum(e) => f.write_str(&e.label),
        }
    }
}

pub(super) fn key(value: &Value) -> Result<Option<Key<'_>>> {
    match value {
        Value::Null => Ok(None),
        Value::Integer(n) => Ok(Some(Key::Integer(*n))),
        Value::Text(s) => Ok(Some(Key::Text(s))),
        Value::Enum(e) => Ok(Some(Key::Enum(e))),
        _ => Err(limit("invalid foreign key value")),
    }
}

pub(super) fn inline(child: &RelationName, reference: crate::sql::parser::Reference) -> Statement {
    Statement::AddForeignKey(
        child.clone(),
        reference.name,
        reference.column,
        reference.parent,
        reference.target,
        reference.on_delete,
    )
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    pub(super) name: String,
    pub(super) column: usize,
    pub(super) parent: u32,
    pub(super) parent_column: usize,
    pub(super) key: u32,
    pub(super) on_delete: DeleteAction,
}

impl Definition {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.name.len()
    }

    pub(super) fn parent<'a>(&self, catalog: &'a Catalog) -> Result<(&'a str, &'a Table)> {
        catalog
            .tables
            .iter()
            .find(|(name, _)| catalog.relation_oids.get(*name) == Some(&self.parent))
            .map(|(name, table)| (name.as_str(), table))
            .ok_or_else(|| limit("invalid foreign key parent"))
    }

    fn check_rows<'a>(
        &self,
        child: &str,
        field: &str,
        rows: &[Vec<Value>],
        parent: &str,
        target: impl Iterator<Item = &'a Vec<Value>>,
        staged: &'a [Vec<Value>],
    ) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        // A self-reference can point forward within the same INSERT or COPY.
        let mut keys = BTreeSet::new();
        for row in target.chain(staged) {
            if let Some(value) = key(&row[self.parent_column])? {
                keys.insert(value);
            }
        }
        for row in rows {
            let Some(value) = key(&row[self.column])? else {
                continue;
            };
            if !keys.contains(&value) {
                let mut error = SqlError::new("23503", format!("insert or update on table \"{child}\" violates foreign key constraint \"{}\"", self.name))
                    .detail(format!("Key ({field})=({value}) is not present in table \"{parent}\"."));
                error.constraint = Some(self.name.clone().into());
                return Err(error);
            }
        }
        Ok(())
    }
}

fn column(table: &Table, name: &str) -> Result<usize> {
    table
        .columns
        .iter()
        .position(|col| col.name == name)
        .ok_or_else(|| SqlError::new("42703", format!("column \"{name}\" does not exist")))
}

fn supporting_keys<'a>(
    catalog: &'a Catalog,
    table: &'a Table,
    column: usize,
) -> impl Iterator<Item = u32> + 'a {
    table
        .primary_key
        .iter()
        .filter(move |pk| !pk.deferred && !table.deferrable(&pk.name) && pk.columns == [column])
        .map(|pk| &pk.name)
        .chain(
            table
                .unique_indexes
                .iter()
                .filter(move |idx| !table.deferrable(&idx.name) && idx.supports_reference(column))
                .map(|idx| &idx.name),
        )
        .filter_map(|name| catalog.relation_oids.get(name).copied())
}

pub(super) fn add(
    catalog: &mut Catalog,
    child: RelationName,
    name: Option<String>,
    source: String,
    (parent, target): (RelationName, Option<String>),
    on_delete: DeleteAction,
    path: SearchPath,
) -> Result<Output> {
    require_writable_with_path(&child, path, "table")?;
    require_writable_with_path(&parent, path, "table")?;
    let owner = table_with_path(catalog, &child, path)?;
    owner.reject_virtual()?;
    let referenced = table_with_path(catalog, &parent, path)?;
    let target = if let Some(target) = target {
        target
    } else {
        let table = referenced;
        let pk = table.primary_key.as_ref().ok_or_else(|| {
            SqlError::new(
                "42704",
                format!(
                    "there is no primary key for referenced table \"{}\"",
                    parent.name
                ),
            )
        })?;
        let [column] = pk.columns.as_slice() else {
            return Err(SqlError::new(
                "42830",
                "number of referencing and referenced columns for foreign key disagree",
            ));
        };
        table.columns[*column].name.clone()
    };
    let name = if let Some(name) = name {
        name
    } else {
        let taken = &catalog.tables[&child.name].constraint_oids;
        (0..=taken.len())
            .map(|n| {
                let suffix = if n == 0 {
                    "fkey".into()
                } else {
                    format!("fkey{n}")
                };
                generated_object_name(&child.name, &source, &suffix)
            })
            .find(|candidate| !taken.contains_key(candidate))
            .ok_or_else(|| limit("foreign key name search exhausted"))?
    };
    let parent_column = column(referenced, &target)?;
    let key = supporting_keys(catalog, referenced, parent_column)
        .next()
        .ok_or_else(|| {
            SqlError::new(
                "42830",
                format!(
                    "there is no unique constraint matching given keys for referenced table \"{}\"",
                    parent.name
                ),
            )
        })?;
    let definition = Definition {
        name,
        column: column(owner, &source)?,
        parent: *catalog
            .relation_oids
            .get(&parent.name)
            .ok_or_else(|| limit("missing parent identity"))?,
        parent_column,
        key,
        on_delete,
    };
    let mut proposed = catalog.clone();
    proposed
        .tables
        .get_mut(&child.name)
        .expect("resolved child table")
        .foreign_keys
        .push(definition);
    proposed.refresh_constraints(&child.name)?;
    proposed.validate()?;
    *catalog = proposed;
    Ok(Output::command("ALTER TABLE"))
}

pub(super) fn validate_metadata(catalog: &Catalog) -> Result<()> {
    for (child, table) in &catalog.tables {
        if table.foreign_keys.len() > MAX_COLUMNS {
            return Err(limit("too many foreign keys on table"));
        }
        let mut names = BTreeSet::new();
        for fk in &table.foreign_keys {
            if fk.name.is_empty() || fk.name.contains('\0') {
                return Err(limit("invalid foreign key name"));
            }
            if !names.insert(&fk.name)
                || table.checks.contains_key(&fk.name)
                || table
                    .primary_key
                    .as_ref()
                    .is_some_and(|pk| pk.name == fk.name)
                || table
                    .not_null_names
                    .as_ref()
                    .is_some_and(|nn| nn.values().any(|name| name == &fk.name))
            {
                return Err(SqlError::new(
                    "42710",
                    format!(
                        "constraint \"{}\" for relation \"{child}\" already exists",
                        fk.name
                    ),
                ));
            }
            let (_, target) = fk.parent(catalog)?;
            if !supporting_keys(catalog, target, fk.parent_column).any(|oid| oid == fk.key) {
                return Err(limit("invalid supporting index for foreign key"));
            }
            let source = table
                .columns
                .get(fk.column)
                .ok_or_else(|| limit("invalid foreign key column"))?;
            let referenced = target
                .columns
                .get(fk.parent_column)
                .ok_or_else(|| limit("invalid referenced column"))?;
            let integer = |ty| matches!(ty, Type::Int2 | Type::Int4 | Type::Int8);
            if !(integer(source.ty) && integer(referenced.ty)
                || matches!(source.ty, Type::Enum(_) | Type::Text) && source.ty == referenced.ty)
            {
                let name = |ty: Type| match ty {
                    Type::Enum(oid) => catalog
                        .enum_types()
                        .definition(oid)
                        .map_or("enum", |def| def.name.as_str()),
                    _ => ty.display_name(),
                };
                let error = SqlError::new(
                    "42804",
                    format!(
                        "foreign key constraint \"{}\" cannot be implemented",
                        fk.name
                    ),
                );
                return Err(error.detail(format!(
                    "Key columns \"{}\" of the referencing table and \"{}\" of the referenced table are of incompatible types: {} and {}.",
                    source.name,referenced.name,name(source.ty),name(referenced.ty)
                )));
            }
        }
    }
    Ok(())
}

pub(super) fn enforce(
    catalog: &Catalog,
    child: &str,
    staged: &[Vec<Value>],
    pending: bool,
) -> Result<()> {
    let owners = std::iter::successors(Some(child), |name| {
        catalog
            .partitions
            .children
            .get(*name)
            .map(|(p, ..)| p.as_str())
    });
    for fk in owners.flat_map(|name| &catalog.tables[name].foreign_keys) {
        let (parent, _) = fk.parent(catalog)?;
        let extra = if pending && parent == child {
            staged
        } else {
            &[]
        };
        fk.check_rows(
            child,
            &catalog.tables[child].columns[fk.column].name,
            staged,
            parent,
            catalog.partition_rows(parent),
            extra,
        )?;
    }
    Ok(())
}

pub(super) fn require_unreferenced(
    catalog: &Catalog,
    name: &str,
    dropping: &BTreeSet<&str>,
) -> Result<()> {
    let Some(&oid) = catalog.relation_oids.get(name) else {
        return Ok(());
    };
    for (child, table) in &catalog.tables {
        if dropping.contains(child.as_str()) {
            continue;
        }
        if table
            .foreign_keys
            .iter()
            .any(|fk| fk.parent == oid || fk.key == oid)
        {
            return Err(SqlError::new(
                "2BP01",
                format!("cannot drop {name} because other objects depend on it"),
            ));
        }
    }
    Ok(())
}
