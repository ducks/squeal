//! Named conversions use the bootstrap conversion kernels. A default can
//! therefore only select the same kernel as the built-in for that pair.
use super::*;
use crate::sql::regclass;
use crate::sql::{conversion_catalog as conversions, parser::administration::Conversion};

const MAX_CONVERSIONS: usize = 128;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::sql::engine) struct Definition {
    namespace: u32,
    name: String,
    source: i64,
    destination: i64,
    procedure: u32,
    default: bool,
}

impl Namespaces {
    pub(super) fn validate_conversions(&self, ids: &mut BTreeSet<u32>) -> Result<()> {
        let mut names = BTreeSet::new();
        let mut defaults = BTreeSet::new();
        if self.conversions.len() > MAX_CONVERSIONS
            || self.conversions.iter().any(|(&oid, d)| {
                u64::from(oid) < FIRST_USER_OID
                    || u64::from(oid) >= self.next_oid
                    || !ids.insert(oid)
                    || d.name.is_empty()
                    || d.name.len() > 63
                    || d.name.contains('\0')
                    || d.namespace != 2200 && self.by_oid(d.namespace).is_none()
                    || !names.insert((d.namespace, &d.name))
                    || d.default && !defaults.insert((d.namespace, d.source, d.destination))
                    || !conversions::supports(d.source, d.destination, d.procedure)
            })
        {
            return Err(limit("invalid stored conversion catalog"));
        }
        Ok(())
    }

    pub(in crate::sql::engine) fn conversion_table(&self) -> Table {
        let mut rows = conversions::rows();
        rows.extend(self.conversions.iter().map(|(&oid, d)| {
            vec![
                Value::Integer(oid.into()),
                Value::Text(d.name.clone()),
                Value::Integer(d.namespace.into()),
                Value::Integer(10),
                Value::Integer(d.source),
                Value::Integer(d.destination),
                Value::Procedure(d.procedure),
                Value::Bool(d.default),
            ]
        }));
        column_catalogs::relation("pg_conversion", conversions::FIELDS, rows)
    }

    pub(super) fn drop_schema_conversions(
        &mut self,
        schema: &str,
        cascade: bool,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<()> {
        let Some(id) = self.oid(schema) else {
            return Ok(());
        };
        for d in self.conversions.values().filter(|d| d.namespace == id) {
            if !cascade {
                return Err(SqlError::new(
                    "2BP01",
                    format!("cannot drop schema \"{schema}\" because other objects depend on it"),
                ));
            }
            notices.push(SqlError::new(
                "00000",
                format!(
                    "drop cascades to conversion {}.{}",
                    regclass::quote(schema),
                    regclass::quote(&d.name)
                ),
            ));
        }
        self.conversions.retain(|_, d| d.namespace != id);
        Ok(())
    }
}

impl Catalog {
    pub(in crate::sql::engine) fn conversion_command(
        &mut self,
        command: Conversion,
        context: EvaluationContext<'_>,
    ) -> Result<&'static str> {
        if context.role_oid.unwrap_or(10) != 10 {
            return Err(SqlError::new(
                "0A000",
                "conversion DDL requires the bootstrap role",
            ));
        }
        let name = match &command {
            Conversion::Create { name, .. } | Conversion::Drop(name) => name,
        };
        let missing = || SqlError::new("42704", format!("conversion \"{name}\" does not exist"));
        if matches!(&command, Conversion::Drop(_))
            && name.catalog_visible()
            && conversions::builtin(&name.name)
        {
            return Err(SqlError::new("0A000", "cannot drop built-in conversions"));
        }
        let schema = match name.schema.as_deref() {
            Some(s) => s,
            None if context.search_path == crate::sql::SearchPath::Public => "public",
            None if matches!(command, Conversion::Drop(_)) => return Err(missing()),
            None => {
                return Err(SqlError::new(
                    "3F000",
                    "no schema has been selected to create in",
                ));
            }
        };
        let ns = &mut self.namespaces;
        let namespace = ns
            .oid(schema)
            .ok_or_else(|| SqlError::new("3F000", format!("schema \"{schema}\" does not exist")))?;
        let prior = ns
            .conversions
            .iter()
            .find_map(|(&id, d)| (d.namespace == namespace && d.name == name.name).then_some(id));
        let Conversion::Create {
            source,
            destination,
            function,
            default,
            ..
        } = &command
        else {
            ns.conversions.remove(&prior.ok_or_else(missing)?);
            return Ok("DROP CONVERSION");
        };
        if namespace != 2200 && ns.by_oid(namespace).is_none() {
            return Err(SqlError::new(
                "0A000",
                "system schema conversions are unsupported",
            ));
        }
        let source = conversions::ddl_encoding(source, "source")?;
        let destination = conversions::ddl_encoding(destination, "destination")?;
        if source == 0 || destination == 0 {
            return Err(SqlError::new(
                "42P17",
                "encoding conversion to or from \"SQL_ASCII\" is not supported",
            ));
        }
        if let Some(s) = &function.schema
            && ns.oid(s).is_none()
        {
            return Err(SqlError::new(
                "3F000",
                format!("schema \"{s}\" does not exist"),
            ));
        }
        let procedure = conversions::lookup(&function.name)
            .filter(|_| function.catalog_visible())
            .ok_or_else(|| {
                let args = "integer, integer, cstring, internal, integer, boolean";
                SqlError::new(
                    "42883",
                    format!("function {function}({args}) does not exist"),
                )
            })?;
        conversions::check_pair(source, destination, procedure)?;
        if prior.is_some() {
            return Err(SqlError::new(
                "42710",
                format!("conversion \"{}\" already exists", name.name),
            ));
        }
        if *default
            && ns.conversions.values().any(|d| {
                d.default
                    && d.namespace == namespace
                    && d.source == source
                    && d.destination == destination
            })
        {
            return Err(SqlError::new(
                "42710",
                "default conversion already exists for these encodings",
            ));
        }
        if ns.conversions.len() >= MAX_CONVERSIONS || ns.next_oid > u64::from(u32::MAX) {
            return Err(limit("conversion catalog is full"));
        }
        ns.conversions.insert(
            ns.next_oid as u32,
            Definition {
                namespace,
                name: name.name.clone(),
                source,
                destination,
                procedure,
                default: *default,
            },
        );
        ns.next_oid += 1;
        Ok("CREATE CONVERSION")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_recovery_validates_links_and_identity() {
        let mut ns = Namespaces::default();
        let id = ns.next_oid as u32;
        ns.next_oid += 2;
        let entry = Definition {
            namespace: 2200,
            name: "latin".into(),
            source: 8,
            destination: 6,
            procedure: conversions::lookup("iso8859_1_to_utf8").unwrap(),
            default: true,
        };
        ns.conversions.insert(id, entry.clone());
        ns.validate().unwrap();
        ns.conversions.insert(
            id + 1,
            Definition {
                name: "other".into(),
                ..entry.clone()
            },
        );
        assert!(ns.validate().is_err());
        ns.conversions.remove(&(id + 1));
        for bad in [
            Definition {
                namespace: 555,
                ..entry.clone()
            },
            Definition {
                source: 6,
                ..entry.clone()
            },
            Definition {
                procedure: 0,
                ..entry.clone()
            },
            Definition {
                name: String::new(),
                ..entry.clone()
            },
        ] {
            ns.conversions.insert(id, bad);
            assert!(ns.validate().is_err());
        }
        ns.conversions.clear();
        ns.conversions.insert(ns.next_oid as u32, entry);
        assert!(ns.validate().is_err());
    }
}
