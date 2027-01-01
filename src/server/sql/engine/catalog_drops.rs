use super::*;
use crate::sql::{parser::administration::CatalogObject, type_metadata};

fn method_id(name: &str) -> Option<u32> {
    type_metadata::ACCESS_METHODS
        .iter()
        .find(|r| r.1 == name)
        .map(|r| r.0)
}

impl Catalog {
    pub(super) fn resolve_drop(
        &self,
        kind: CatalogObject,
        name: RelationName,
        missing_ok: bool,
        context: EvaluationContext,
        notices: &mut Vec<SqlError>,
    ) -> Result<Output> {
        use CatalogObject::*;
        let (label, tag) = match &kind {
            Search { label, tag, .. } => (*label, *tag),
            AccessMethod => ("access method", "DROP ACCESS METHOD"),
            Extension => ("extension", "DROP EXTENSION"),
            Language => ("language", "DROP LANGUAGE"),
            OpClass(_) => ("operator class", "DROP OPERATOR CLASS"),
            OpFamily(_) => ("operator family", "DROP OPERATOR FAMILY"),
            Collation => ("collation", "DROP COLLATION"),
        };
        let mut absent = |code, message: String| {
            if !missing_ok {
                return Err(SqlError::new(code, message));
            }
            notices.push(SqlError::new("00000", format!("{message}, skipping")));
            Ok(Output::command(tag))
        };
        let mut suffix = String::new();
        let exists = match &kind {
            AccessMethod => method_id(&name.name).is_some(),
            Extension => {
                self.enum_types().extension_installed(&name.name) || name.name == "plpgsql"
            }
            Language => matches!(name.name.as_str(), "sql" | "plpgsql" | "internal" | "c"),
            Search { .. } | Collation | OpClass(_) | OpFamily(_) => {
                let mut namespaces = vec![11i64];
                if let Some(schema) = &name.schema {
                    let Some(id) = self.namespaces.oid(schema) else {
                        return absent("3F000", format!("schema \"{schema}\" does not exist"));
                    };
                    namespaces = vec![i64::from(id)];
                } else {
                    for schema in context
                        .path_text
                        .unwrap_or("public")
                        .split(',')
                        .map(str::trim)
                    {
                        if let Some(oid) = self.namespaces.oid(schema) {
                            namespaces.push(i64::from(oid));
                        }
                    }
                }
                if let Search { relation, .. } = &kind {
                    catalog_links::bootstrap(relation).rows.iter().any(|row|matches!(&row[..], [_,Value::Text(n),Value::Integer(ns),..] if n==&name.name&&namespaces.contains(ns)))
                } else if let OpClass(method) | OpFamily(method) = &kind {
                    // USING names a required object even under IF EXISTS.
                    let id = method_id(method).ok_or_else(|| {
                        SqlError::new(
                            "42704",
                            format!("access method \"{method}\" does not exist"),
                        )
                    })?;
                    suffix = format!(" for access method \"{method}\"");
                    let relation = if matches!(kind, OpClass(_)) {
                        "pg_opclass"
                    } else {
                        "pg_opfamily"
                    };
                    let objects = hash_class::table(self, relation);
                    objects.rows.iter().any(|row|matches!(&row[..], [_,Value::Integer(m),Value::Text(n),Value::Integer(ns),..] if *m==i64::from(id)&&n==&name.name&&namespaces.contains(ns)))
                } else {
                    // User collation aliases are confined to public.
                    namespaces.contains(&11)
                        && system_catalogs::table("pg_collation").is_some_and(|t| {
                            t.rows
                                .iter()
                                .any(|r| matches!(&r[1],Value::Text(n) if n==&name.name))
                        })
                }
            }
        };
        if exists {
            return Err(SqlError::new(
                "0A000",
                format!("dropping an installed {label} is unsupported"),
            ));
        }
        absent(
            "42704",
            format!("{label} \"{name}\" does not exist{suffix}"),
        )
    }
}
