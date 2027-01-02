use super::super::parser::{self, ExprKind};
use super::*;

const MAX_CHECKS: usize = 32;
const MAX_EXPRESSION_BYTES: usize = 8192;

pub(super) fn bytes(checks: &BTreeMap<String, String>) -> usize {
    checks
        .iter()
        .map(|(name, sql)| name.len() + sql.len() + 128)
        .sum()
}

fn scalar(ty: Type) -> bool {
    matches!(
        ty,
        Type::Unknown
            | Type::Bool
            | Type::Int2
            | Type::Int4
            | Type::Int8
            | Type::Float4
            | Type::Float8
            | Type::Numeric
            | Type::NumericModified { .. }
            | Type::Text
            | Type::Varchar(_)
            | Type::Name
            | Type::Char
            | Type::Oid
    )
}

fn supported(expr: &Expr, columns: &[Column], depth: usize, context: BindingContext) -> Result<()> {
    if depth > 64 {
        return Err(limit("CHECK expression depth limit exceeded"));
    }
    let child = |e: &Expr| supported(e, columns, depth + 1, context);
    let unsupported = || {
        SqlError::new(
            "0A000",
            "CHECK expression is outside the supported immutable subset",
        )
    };
    match &expr.kind {
        ExprKind::Literal(_, ty) if scalar(*ty) => Ok(()),
        ExprKind::Call(name, args)
            if name == "length"
                && args.len() == 1
                && matches!(args[0].kind, ExprKind::Column(..)) =>
        {
            if matches!(bind::bind(&args[0], columns)?.ty, Type::Text | Type::Bytea) {
                Ok(())
            } else {
                Err(unsupported())
            }
        }
        ExprKind::Call(name, args)
            if name == "cardinality"
                && matches!(
                    args.as_slice(),
                    [Expr {
                        kind: ExprKind::Column(..),
                        ..
                    }]
                ) =>
        {
            if matches!(bind::bind(&args[0], columns)?.ty, Type::Array(_)) {
                Ok(())
            } else {
                Err(unsupported())
            }
        }
        ExprKind::Field(inner, _) if matches!(inner.kind, ExprKind::Column(..)) => {
            if scalar(bind::bind_with_context(expr, columns, context)?.ty) {
                Ok(())
            } else {
                Err(unsupported())
            }
        }
        ExprKind::Column(_, _) => {
            let bound = bind::bind(expr, columns)?;
            if scalar(bound.ty) {
                Ok(())
            } else {
                Err(unsupported())
            }
        }
        ExprKind::Cast(inner, Type::Composite(id), ..)
            if context
                .enums
                .is_some_and(|r| r.base.row_types.values().any(|(_, oid)| oid == id)) =>
        {
            match &inner.kind {
                ExprKind::Literal(_, Type::Unknown) => Ok(()),
                ExprKind::Row(fields) => fields.iter().try_for_each(child),
                _ => Err(unsupported()),
            }
        }
        ExprKind::Cast(inner, target, ..) if scalar(*target) => {
            child(inner)?;
            let source = bind::bind_with_context(inner, columns, context)?.ty;
            // Float text output depends on extra_float_digits; checks must be
            // reproducible during recovery without session settings.
            if matches!(source, Type::Float4 | Type::Float8)
                && matches!(target, Type::Text | Type::Varchar(_) | Type::Name)
            {
                return Err(unsupported());
            }
            Ok(())
        }
        ExprKind::Not(inner)
        | ExprKind::Field(inner, _)
        | ExprKind::BitNot(inner)
        | ExprKind::UnaryPlus(inner)
        | ExprKind::UnaryMinus(inner)
        | ExprKind::Is(inner, ..) => child(inner),
        ExprKind::Binary(op, left, right)
            if matches!(
                op.as_str(),
                "and" | "or" | "=" | "<>" | "!=" | "<" | ">" | "<=" | ">="
            ) =>
        {
            child(left)?;
            child(right)
        }
        _ => Err(unsupported()),
    }
}

fn bound_bytes(bound: &Bound) -> usize {
    128 + match &bound.kind {
        Kind::Literal(value) => value.bytes(),
        Kind::Field(inner, _)
        | Kind::CharLength(inner, _)
        | Kind::Cast(inner, _)
        | Kind::UnaryPlus(inner)
        | Kind::UnaryMinus(inner)
        | Kind::Not(inner)
        | Kind::Is(inner, ..) => bound_bytes(inner),
        Kind::Binary(_, left, right) => bound_bytes(left) + bound_bytes(right),
        Kind::Row(args) | Kind::Identifier(_, args, _) => args.iter().map(bound_bytes).sum(),
        _ => 0,
    }
}

pub(super) fn plan_bytes(plan: &[(String, Bound)]) -> usize {
    plan.iter()
        .map(|(name, bound)| name.len() + bound_bytes(bound))
        .sum()
}

pub(super) fn active(table: &Table, catalog: &Catalog) -> Result<Vec<(String, Bound)>> {
    let mut plan = compile(&table.checks, &table.columns, catalog)?;
    plan.retain(|(label, _)| {
        !table
            .constraint_oids
            .get(label)
            .is_some_and(|id| id.unenforced)
    });
    Ok(plan)
}
pub(super) fn compile(
    checks: &BTreeMap<String, String>,
    columns: &[Column],
    catalog: &Catalog,
) -> Result<Vec<(String, Bound)>> {
    if checks.len() > MAX_CHECKS {
        return Err(limit("CHECK constraint count limit exceeded"));
    }
    let mut retained = 0;
    checks
        .iter()
        .map(|(name, sql)| {
            if name.is_empty()
                || name.len() > 63
                || name.contains('\0')
                || sql.is_empty()
                || sql.len() > MAX_EXPRESSION_BYTES
                || sql.contains('\0')
            {
                return Err(limit("invalid or oversized CHECK definition"));
            }
            let expr = parser::stored_expression_with_types(sql, Some(catalog.enum_types()))?;
            let context = BindingContext {
                enums: Some(catalog.enum_types()),
                ..Default::default()
            };
            supported(&expr, columns, 0, context)?;
            let bound = bind::bind_with_context(&expr, columns, context)?;
            let ty = bound.ty;
            let bound = bind::boolean_expr(bound).map_err(|mut error| {
                if error.code == "42804" {
                    error.message = format!(
                        "argument of CHECK must be type boolean, not type {}",
                        ty.display_name()
                    );
                }
                error
            })?;
            retained += name.len() + bound_bytes(&bound);
            if retained > 1024 * 1024 {
                return Err(limit("compiled CHECK memory limit exceeded"));
            }
            Ok((name.clone(), bound))
        })
        .collect()
}

// CHECK names and pg_constraint must agree on references, including
// arguments of immutable functions. PostgreSQL preserves first-use order.
pub(super) fn row_casts(sql: &str, types: &crate::sql::enums::Registry) -> Result<BTreeSet<u32>> {
    let mut ids = BTreeSet::new();
    let mut expr = parser::stored_expression_with_types(sql, Some(types))?;
    view_query::expressions(&mut expr, &mut |node| {
        if let ExprKind::Cast(_, Type::Composite(id), ..) = node.kind {
            ids.insert(id);
        }
        Ok(())
    })?;
    Ok(ids)
}

pub(super) fn referenced_columns(sql: &str, catalog: &Catalog) -> Result<Vec<String>> {
    let mut columns = Vec::new();
    let mut expr = parser::stored_expression_with_types(sql, Some(catalog.enum_types()))?;
    view_query::expressions(&mut expr, &mut |node| {
        if let ExprKind::Column(_, name) = &node.kind {
            if !columns.contains(name) {
                columns.push(name.clone());
            }
        }
        Ok(())
    })?;
    Ok(columns)
}

pub(super) fn choose(
    table: &str,
    explicit: Option<String>,
    sql: &str,
    used: &BTreeSet<String>,
    catalog: &Catalog,
) -> Result<String> {
    if let Some(name) = explicit {
        return Ok(name);
    }
    let columns = referenced_columns(sql, catalog)?;
    for n in 0..=used.len() {
        let label = if n == 0 {
            "check".to_owned()
        } else {
            format!("check{n}")
        };
        let name = if columns.len() == 1 {
            generated_object_name(table, columns.first().unwrap(), &label)
        } else {
            format!("{}_{label}", clip_identifier(table, 62 - label.len()))
        };
        if !used.contains(&name) {
            return Ok(name);
        }
    }
    Err(limit("CHECK constraint name capacity exceeded"))
}

pub(super) fn validate(
    table: &Table,
    constraint: &str,
    key: &str,
    catalog: &Catalog,
) -> Result<()> {
    let mut plan = active(table, catalog)?;
    plan.retain(|(label, _)| label == constraint);
    for row in &table.rows {
        if let Err(error) = enforce(&plan, row, key) {
            if error.code == "23514" {
                return Err(SqlError::new(
                    "23514",
                    format!(
                        r#"check constraint "{constraint}" of relation "{key}" is violated by some row"#
                    ),
                ));
            }
            return Err(error);
        }
    }
    Ok(())
}

pub(super) fn add(
    catalog: &mut Catalog,
    name: RelationName,
    constraint: Option<String>,
    sql: String,
    skip: bool,
    path: crate::sql::SearchPath,
    notices: &mut Vec<crate::sql::Notice>,
) -> Result<Output> {
    require_writable_with_path(&name, path, "relation")?;
    table_with_path(catalog, &name, path)?;
    let constraint = choose(
        &name.name,
        constraint,
        &sql,
        &catalog.constraint_names(),
        catalog,
    )?;
    let mut staged = catalog.clone();
    for key in std::iter::once(name.name.as_str()).chain(catalog.descendants(&name.name)) {
        let table = &catalog.tables[key];
        table.reject_virtual()?;
        if let Some(identity) = table.constraint_oids.get(&constraint) {
            if key != name.name
                && catalog.partitioned(&name.name)
                && table.checks.get(&constraint) == Some(&sql)
                && !identity.no_inherit
                && !identity.unenforced
                && identity.unvalidated == skip
            {
                staged
                    .tables
                    .get_mut(key)
                    .unwrap()
                    .constraint_oids
                    .get_mut(&constraint)
                    .unwrap()
                    .local = false;
                notices.push(SqlError::new(
                    "00000",
                    format!(r#"merging constraint "{constraint}" with inherited definition"#),
                ));
                continue;
            }
            return Err(SqlError::new(
                "42710",
                format!(r#"constraint "{constraint}" for relation "{key}" already exists"#),
            ));
        }
        let child = staged.tables.get_mut(key).unwrap();
        child.checks.insert(constraint.clone(), sql.clone());
        if !skip {
            validate(child, &constraint, key, catalog)?;
        }
        staged.refresh_constraints(key)?;
        if skip {
            staged
                .tables
                .get_mut(key)
                .unwrap()
                .constraint_oids
                .get_mut(&constraint)
                .unwrap()
                .unvalidated = true;
        }
        if key != name.name {
            staged
                .tables
                .get_mut(key)
                .unwrap()
                .constraint_oids
                .get_mut(&constraint)
                .unwrap()
                .local = false;
        }
    }
    staged.validate()?;
    *catalog = staged;
    Ok(Output::command("ALTER TABLE"))
}

pub(super) fn drop_checks(
    catalog: &mut Catalog,
    name: RelationName,
    constraints: Vec<String>,
    path: crate::sql::SearchPath,
) -> Result<Output> {
    require_writable_with_path(&name, path, "relation")?;
    let table = table_with_path(catalog, &name, path)?;
    let mut staged = catalog.clone();
    for constraint in constraints {
        if !staged.tables[&name.name].checks.contains_key(&constraint) {
            if staged.tables[&name.name]
                .constraint_oids
                .contains_key(&constraint)
            {
                return Err(SqlError::new(
                    "0A000",
                    "multiple constraint drops require CHECK constraints",
                ));
            }
            return Err(SqlError::new(
                "42704",
                format!(
                    r#"constraint "{constraint}" of relation "{}" does not exist"#,
                    name.name
                ),
            ));
        }
        if !table
            .constraint_oids
            .get(&constraint)
            .is_some_and(|id| id.local)
        {
            return Err(SqlError::new(
                "42P16",
                format!(
                    r#"cannot drop inherited constraint "{constraint}" of relation "{}""#,
                    name.name
                ),
            ));
        }

        for key in std::iter::once(name.name.as_str()).chain(catalog.descendants(&name.name)) {
            let child = staged.tables.get_mut(key).unwrap();
            if child.checks.remove(&constraint).is_none() {
                return Err(limit("missing inherited check constraint"));
            }
            staged.refresh_constraints(key)?;
        }
    }
    staged.validate()?;
    *catalog = staged;
    Ok(Output::command("ALTER TABLE"))
}

pub(super) fn failing_row(row: &[Value]) -> String {
    format!("Failing row contains ({}).", row_values(row))
}

pub(super) fn row_values(row: &[Value]) -> String {
    row.iter()
        .map(|v| {
            let mut text = v
                .wire_with_context(EvaluationContext::default())
                .unwrap_or_else(|| "null".into());
            if text.len() > 64 {
                let mut end = 64;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
                text.push_str("...");
            }
            text
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn enforce(checks: &[(String, Bound)], row: &[Value], table: &str) -> Result<()> {
    // PostgreSQL evaluates named CHECKs alphabetically, after NOT NULL.
    for (name, expr) in checks {
        match bind::evaluate(expr, row, &[], EvaluationContext::default())? {
            Value::Bool(true) | Value::Null => {}
            Value::Bool(false) => {
                return Err(SqlError::new(
                    "23514",
                    format!(
                        "new row for relation \"{table}\" violates check constraint \"{name}\""
                    ),
                )
                .detail(failing_row(row)));
            }
            _ => {
                return Err(SqlError::new(
                    "XX000",
                    "CHECK expression did not return boolean",
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    #[test]
    fn false_rejects_atomically_and_null_passes() {
        let mut catalog = Catalog::default();
        run(
            "CREATE TABLE checked (n int, CONSTRAINT positive CHECK (n>0))",
            &mut catalog,
        )
        .unwrap();
        run("INSERT INTO checked VALUES (NULL),(1)", &mut catalog).unwrap();
        assert_eq!(
            run("INSERT INTO checked VALUES (2),(-1)", &mut catalog)
                .err()
                .unwrap()
                .code,
            "23514"
        );
        assert_eq!(
            run("SELECT n FROM checked", &mut catalog)
                .unwrap()
                .rows
                .len(),
            2
        );
    }

    #[test]
    fn recovery_proofs_and_prepared_schema_include_checks_and_column_names() {
        let mut catalog = Catalog::default();
        run(
            "CREATE TABLE checked (n int, m int, CONSTRAINT positive CHECK (n>0))",
            &mut catalog,
        )
        .unwrap();
        run("INSERT INTO checked VALUES (1,-1)", &mut catalog).unwrap();
        catalog.validate().unwrap();
        let plan = prepare_insert(
            RelationName::new(None, "checked".into()),
            None,
            vec![vec![
                Expr {
                    position: 1,
                    kind: ExprKind::Literal(Value::Integer(2), Type::Int4),
                },
                Expr {
                    position: 1,
                    kind: ExprKind::Literal(Value::Integer(3), Type::Int4),
                },
            ]],
            &catalog,
            &[],
        )
        .unwrap();
        let mut changed = catalog.clone();
        changed
            .tables
            .get_mut("checked")
            .unwrap()
            .checks
            .insert("positive".into(), "n<0".into());
        assert_eq!(changed.validate().err().unwrap().code, "23514");
        assert_eq!(plan.validate_schema(&changed).err().unwrap().code, "0A000");
        let mut renamed = catalog.clone();
        let columns = &mut renamed.tables.get_mut("checked").unwrap().columns;
        columns[0].name = "m".into();
        columns[1].name = "n".into();
        assert_eq!(renamed.validate().err().unwrap().code, "23514");
        let restored: Catalog =
            serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
        restored.validate().unwrap();
    }

    #[test]
    fn compiled_expansion_is_bounded_and_legacy_tables_have_no_checks() {
        let expr = vec!["1e4000>0"; 16].join(" AND ");
        let checks = (0..32).map(|i| (format!("c{i}"), expr.clone())).collect();
        assert_eq!(
            compile(&checks, &[], &Catalog::default())
                .err()
                .unwrap()
                .code,
            "54000"
        );
        let mut catalog = Catalog::default();
        run("CREATE TABLE legacy (n int)", &mut catalog).unwrap();
        run("INSERT INTO legacy VALUES (-1)", &mut catalog).unwrap();
        let mut encoded = serde_json::to_value(&catalog).unwrap();
        encoded["tables"]["legacy"]
            .as_object_mut()
            .unwrap()
            .remove("checks");
        let restored: Catalog = serde_json::from_value(encoded).unwrap();
        restored.validate().unwrap();
        assert!(restored.tables["legacy"].checks.is_empty());
    }

    #[test]
    fn unsupported_context_and_expression_injection_are_rejected() {
        for sql in [
            "CREATE TABLE c (n int, CONSTRAINT x CHECK (now() IS NOT NULL))",
            "CREATE TABLE c (n int, CONSTRAINT x CHECK ($1>0))",
            "CREATE TABLE c (n int, CHECK (now() IS NOT NULL))",
            "CREATE TABLE c (n int, CONSTRAINT x CHECK (n>0) NOT VALID)",
        ] {
            assert_eq!(
                run(sql, &mut Catalog::default()).err().unwrap().code,
                "0A000",
                "{sql}"
            );
        }
        let mut catalog = Catalog::default();
        run(
            "CREATE TABLE c (n int, CONSTRAINT x CHECK (n>0))",
            &mut catalog,
        )
        .unwrap();
        for sql in [
            "true; DROP TABLE c",
            "n>0 FROM c",
            "absent>0",
            "1",
            "now() IS NOT NULL",
        ] {
            catalog
                .tables
                .get_mut("c")
                .unwrap()
                .checks
                .insert("x".into(), sql.into());
            assert!(catalog.validate().is_err(), "{sql}");
        }
    }
}
