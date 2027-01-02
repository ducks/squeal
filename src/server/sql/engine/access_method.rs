use super::*;
use crate::sql::type_metadata::{self, ACCESS_METHODS};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Method {
    pub(super) oid: u32,
    pub(super) handler: u32,
}

impl Catalog {
    pub(super) fn create_method(
        &mut self,
        name: String,
        table: bool,
        handler: RelationName,
    ) -> Result<&'static str> {
        if self.methods.contains_key(&name) || ACCESS_METHODS.iter().any(|m| m.1 == name) {
            return Err(SqlError::new(
                "42710",
                format!("access method \"{name}\" already exists"),
            ));
        }
        let oid = type_metadata::raw_signatures()
            .find_map(|(oid, n, args)| {
                (handler.catalog_visible() && n == handler.name && args == "2281").then_some(oid)
            })
            .ok_or_else(|| {
                SqlError::new(
                    "42883",
                    format!("function {handler}(internal) does not exist"),
                )
            })?;
        let kind = if table { b't' } else { b'i' };
        if !ACCESS_METHODS.iter().any(|m| m.2 == oid && m.3 == kind) {
            let result = if table {
                "table_am_handler"
            } else {
                "index_am_handler"
            };
            return Err(SqlError::new(
                "42809",
                format!("function {handler} must return type {result}"),
            ));
        }
        let id = self.reserve_relation_oid()?;
        self.methods.insert(
            name,
            Method {
                oid: id,
                handler: oid,
            },
        );
        Ok("CREATE ACCESS METHOD")
    }

    pub(super) fn validate_methods(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        for (name, method) in &self.methods {
            if self.methods.len() > MAX_RELATIONS
                || name.is_empty()
                || name.len() > 63
                || name.contains('\0')
                || method.oid < 16384
                || u64::from(method.oid) >= self.next_relation_oid.unwrap_or_default()
                || !seen.insert(method.oid)
                || ACCESS_METHODS.iter().any(|m| m.1 == name)
                || !ACCESS_METHODS.iter().any(|m| m.2 == method.handler)
            {
                return Err(limit("invalid access method definition"));
            }
        }
        Ok(())
    }

    pub(super) fn method_catalog(&self) -> Table {
        let mut table = system_catalogs::table("pg_am")
            .expect("builtin methods")
            .clone();
        for (name, method) in &self.methods {
            let kind = ACCESS_METHODS
                .iter()
                .find(|m| m.2 == method.handler)
                .expect("validated handler")
                .3;
            table.rows.extend(vec![vec![
                Value::Integer(method.oid.into()),
                Value::Text(name.clone()),
                Value::Procedure(method.handler),
                Value::Byte(kind),
            ]]);
        }
        table
    }
}
