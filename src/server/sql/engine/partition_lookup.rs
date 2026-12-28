use super::*;
use std::sync::LazyLock;

pub(super) static CLASS: LazyLock<RelationName> =
    LazyLock::new(|| RelationName::new(Some("pg_catalog".into()), "pg_class".into()));
pub(super) static INHERITS: LazyLock<RelationName> =
    LazyLock::new(|| RelationName::new(Some("pg_catalog".into()), "pg_inherits".into()));

pub(super) fn plan<'a>(
    name: String,
    args: Vec<Expr>,
    catalog: &'a Catalog,
    context: BindingContext,
) -> Result<SourcePlan<'a>> {
    let invalid = || {
        SqlError::new(
            "42883",
            "pg_partition_ancestors requires one regclass argument",
        )
    };
    let [arg] = args.as_slice() else {
        return Err(invalid());
    };
    let value = bind::bind_with_context(arg, &[], context)?;
    if !matches!(
        value.ty,
        Type::Unknown | Type::Regclass | Type::Oid | Type::Int4 | Type::Int2 | Type::Int8
    ) {
        return Err(invalid());
    }
    Ok(SourcePlan {
        columns: vec![Column {
            qualifier: Some(name),
            name: "relid".into(),
            ty: Type::Regclass,
        }],
        kind: SourceKind::PartitionAncestors(
            Box::new(bind::coerce(value, Type::Regclass)?),
            table(catalog, &CLASS)?,
            table(catalog, &INHERITS)?,
        ),
    })
}

pub(super) fn rows(value: Value, classes: &Table, parents: &Table) -> Result<Vec<Vec<Value>>> {
    let Value::Relation(mut oid) = value else {
        if value == Value::Null {
            return Ok(vec![]);
        }
        return Err(limit("invalid partition relation"));
    };
    let column = |name: &str| {
        classes
            .columns
            .iter()
            .position(|c| c.name == name)
            .ok_or_else(|| limit("missing partition metadata"))
    };
    let kind = column("relkind")?;
    let partition = column("relispartition")?;
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    loop {
        if !seen.insert(oid) {
            return Err(limit("cycle in partition ancestry"));
        }
        let key = Value::Integer(oid.into());
        let Some(row) = classes.rows.iter().find(|r| r[0] == key) else {
            break;
        };
        let child = row[partition] == Value::Bool(true);
        // Ordinary inheritance also populates pg_inherits, but never forms a partition tree.
        if !child && !matches!(row[kind], Value::Byte(b'p' | b'I')) {
            break;
        }
        result.push(vec![Value::Relation(oid)]);
        if !child {
            break;
        }
        let Some(parent) = parents.rows.iter().find(|r| r[0] == key) else {
            break;
        };
        let Value::Integer(id) = parent[1] else {
            return Err(limit("invalid partition parent"));
        };
        oid = id as u32;
    }
    Ok(result)
}
