use super::*;

pub(super) fn execute(
    catalog: &mut Catalog,
    name: RelationName,
    column: String,
    expr: Option<Expr>,
    context: BindingContext,
) -> Result<Output> {
    require_writable_with_path(&name, context.search_path, "relation")?;
    if catalog.sequences.contains_key(&name.name) {
        return Err(SqlError::new(
            "42809",
            format!("\"{}\" is not a table", name.name),
        ));
    }
    let target = table_with_path(catalog, &name, context.search_path)?;
    let index = target
        .columns
        .iter()
        .position(|c| c.name == column)
        .ok_or_else(|| {
            SqlError::new(
                "42703",
                format!(
                    "column \"{column}\" of relation \"{}\" does not exist",
                    name.name
                ),
            )
        })?;
    if target.generation(index).is_some() {
        return Err(SqlError::new(
            "0A000",
            "cannot alter the default of a generated or identity column",
        ));
    }
    // Bind and budget the replacement before changing dependencies or stored metadata.
    let mut replacement = expr
        .as_ref()
        .map(|expr| {
            defaults::StoredDefault::new_with_catalog(
                expr,
                &target.columns[index],
                catalog,
                context,
            )
        })
        .transpose()?;
    if let Some(default) = replacement.as_mut().filter(|d| !d.is_null_constant()) {
        default.oid = Some(
            catalog
                .default_ids()?
                .next()
                .ok_or_else(|| limit("default OID space exhausted"))?,
        );
    }
    let bytes = catalog.metadata_bytes()
        + catalog.ownership_bytes()
        + catalog.relation_oid_bytes()
        + catalog
            .sequences
            .iter()
            .map(|(name, definition)| definition.bytes(name))
            .sum::<usize>()
        + catalog
            .tables
            .values()
            .map(|table| {
                table
                    .defaults
                    .values()
                    .map(defaults::StoredDefault::bytes)
                    .sum::<usize>()
                    + table.rows.bytes()
            })
            .sum::<usize>();
    let previous = target
        .defaults
        .get(&index)
        .map_or(0, defaults::StoredDefault::bytes);
    bytes
        .checked_sub(previous)
        .and_then(|n| {
            n.checked_add(
                replacement
                    .as_ref()
                    .map_or(0, defaults::StoredDefault::bytes),
            )
        })
        .filter(|n| *n <= MAX_CATALOG_BYTES)
        .ok_or_else(|| limit("volatile catalog memory limit exceeded"))?;
    let target = catalog.tables.get_mut(&name.name).expect("validated table");
    if let Some(default) = replacement {
        target.defaults.insert(index, default);
    } else {
        target.defaults.remove(&index);
    }
    Ok(Output::command("ALTER TABLE"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    #[test]
    fn failed_replacement_preserves_default_and_dependency() {
        let mut catalog = Catalog::default();
        run("CREATE SEQUENCE ids", &mut catalog).unwrap();
        run(
            "CREATE TABLE entries (id int DEFAULT nextval('ids'))",
            &mut catalog,
        )
        .unwrap();
        let before = serde_json::to_value(&catalog).unwrap();
        assert!(
            run(
                "ALTER TABLE entries ALTER id SET DEFAULT 'invalid'",
                &mut catalog
            )
            .is_err()
        );
        assert_eq!(serde_json::to_value(&catalog).unwrap(), before);
        assert!(run("DROP SEQUENCE ids", &mut catalog).is_err());
        run("ALTER TABLE entries ALTER id DROP DEFAULT", &mut catalog).unwrap();
        run("DROP SEQUENCE ids", &mut catalog).unwrap();
        catalog.validate().unwrap();
    }

    #[test]
    fn defaults_do_not_rewrite_rows_and_roundtrip_metadata() {
        let mut catalog = Catalog::default();
        for sql in [
            "CREATE TABLE entries (id int DEFAULT 1)",
            "INSERT INTO entries DEFAULT VALUES",
            "ALTER TABLE ONLY public.entries ALTER COLUMN id SET DEFAULT 2",
            "INSERT INTO entries DEFAULT VALUES",
            "ALTER TABLE entries ALTER id DROP DEFAULT",
            "ALTER TABLE entries ALTER id DROP DEFAULT",
            "INSERT INTO entries DEFAULT VALUES",
        ] {
            run(sql, &mut catalog).unwrap();
        }
        let rows = run("SELECT * FROM entries ORDER BY id", &mut catalog)
            .unwrap()
            .rows;
        assert_eq!(
            rows,
            vec![
                vec![Value::Integer(1)],
                vec![Value::Integer(2)],
                vec![Value::Null]
            ]
        );
        let mut recovered: Catalog =
            serde_json::from_value(serde_json::to_value(&catalog).unwrap()).unwrap();
        recovered.validate().unwrap();
        assert_eq!(
            run("SELECT * FROM entries ORDER BY id", &mut recovered)
                .unwrap()
                .rows,
            rows
        );
    }
}
