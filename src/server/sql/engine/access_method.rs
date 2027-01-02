use super::*;
use crate::sql::type_metadata::{self, ACCESS_METHODS};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Method {
    pub(super) oid: u32,
    pub(super) handler: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) box_class: Option<(String, u32)>,
}

impl Method {
    pub(super) fn heap(&self) -> bool {
        ACCESS_METHODS
            .iter()
            .any(|entry| entry.2 == self.handler && entry.3 == b't')
    }
}

impl Catalog {
    pub(super) fn drop_method(&mut self, name: &str) -> Result<&'static str> {
        let method = self.methods[name].oid;
        let mut dependents = self
            .tables
            .iter()
            .filter(|(_, t)| t.options.as_ref().and_then(|o| o.method) == Some(method))
            // A partition already reached by automatic deletion through its
            // parent does not add another RESTRICT diagnostic.
            .filter(|(key, _)| {
                let mut child = *key;
                while let Some((parent, ..)) = self.partitions.children.get(child) {
                    if self
                        .tables
                        .get(parent)
                        .and_then(|t| t.options.as_ref()?.method)
                        == Some(method)
                    {
                        return false;
                    }
                    child = parent;
                }
                true
            })
            .map(|(key, _)| {
                let kind = if self.materialized(key) {
                    "materialized view"
                } else {
                    "table"
                };
                (
                    self.relation_oids[key],
                    format!(
                        "{kind} {} depends on access method {name}",
                        crate::sql::relation::unqualified(key)
                    ),
                )
            })
            .collect::<Vec<_>>();
        if let Some((class, _)) = &self.methods[name].box_class {
            for key in self
                .tables
                .values()
                .flat_map(|t| &t.gist_indexes)
                .filter(|i| i.alias == Some(method))
            {
                dependents.push((
                    self.relation_oids[&key.name],
                    format!(
                        "index {} depends on operator class {class} for access method {name}",
                        key.name
                    ),
                ));
            }
        }
        if !dependents.is_empty() {
            dependents.sort_by_key(|(oid, _)| *oid);
            let detail = dependents
                .into_iter()
                .map(|(_, line)| line)
                .collect::<Vec<_>>()
                .join("\n");
            return Err(SqlError::new(
                "2BP01",
                format!("cannot drop access method {name} because other objects depend on it"),
            )
            .detail(detail)
            .hint("Use DROP ... CASCADE to drop the dependent objects too."));
        }
        self.methods.remove(name);
        self.column_catalogs = Default::default();
        Ok("DROP ACCESS METHOD")
    }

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
                box_class: None,
            },
        );
        Ok("CREATE ACCESS METHOD")
    }

    pub(super) fn validate_methods(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        for (name, method) in &self.methods {
            if let Some((class, first)) = &method.box_class
                && (!method.gist()
                    || class.is_empty()
                    || class.len() > 63
                    || class.contains('\0')
                    || *first < 16384
                    || u64::from(*first) + 18 >= self.next_relation_oid.unwrap_or_default()
                    || (*first..=*first + 18).any(|oid| !seen.insert(oid)))
            {
                return Err(limit("invalid GiST box operator class"));
            }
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
        for table in self.tables.values() {
            for index in &table.gist_indexes {
                if let Some(id) = index.alias
                    && (index.partitioned
                        || table
                            .columns
                            .get(index.column)
                            .is_none_or(|c| c.ty != crate::sql::geometry::spatial::BOX)
                        || !self
                            .methods
                            .values()
                            .any(|m| m.oid == id && m.box_class.is_some()))
                {
                    return Err(limit("invalid registered GiST index"));
                }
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

impl Catalog {
    pub(super) fn alter_method(
        &mut self,
        name: RelationName,
        methods: Vec<Option<String>>,
        view: bool,
        context: EvaluationContext,
    ) -> Result<Output> {
        require_writable_with_path(&name, context.search_path, "relation")?;
        let mut table = table_with_path(self, &name, context.search_path)?.clone();
        if self.materialized(&name.name) != view {
            return Err(SqlError::new(
                "42809",
                "wrong relation kind for access method change",
            ));
        }
        if let Some(role) = context.role_oid
            && role != 10
        {
            self.check_relation_owner(role, &name.name, "table")?;
        }
        let root = self.partitioned(&name.name);
        let old = table
            .options
            .as_ref()
            .and_then(|o| o.method)
            .or((!root).then_some(2));
        let mut method = old;
        for requested in methods {
            if method != old {
                return Err(SqlError::new(
                    "0A000",
                    "cannot have multiple SET ACCESS METHOD subcommands",
                ));
            }
            method = match requested {
                Some(name) => Some(self.table_method(&name)?),
                None if root => None,
                None => Some(self.table_method(context.default_method.unwrap_or("heap"))?),
            };
        }
        if old != method {
            table.options.get_or_insert_with(Default::default).method = method;
            if !root {
                table.rows = rows::Rows::from(table.rows.to_vec());
                table.heap = None;
                table.rebuild_with_context(context.maintenance())?;
            }
            let mut staged = self.clone();
            staged.tables.insert(name.name, table);
            staged.column_catalogs = Default::default();
            staged.class_catalog.take();
            staged.validate()?;
            *self = staged;
        }
        Ok(Output::command(if view {
            "ALTER MATERIALIZED VIEW"
        } else {
            "ALTER TABLE"
        }))
    }
}

impl Method {
    fn gist(&self) -> bool {
        ACCESS_METHODS
            .iter()
            .any(|entry| entry.2 == self.handler && entry.1 == "gist")
    }
}
impl Catalog {
    pub(super) fn create_box_class(
        &mut self,
        spec: crate::sql::parser::administration::BoxClass,
        path: crate::sql::SearchPath,
    ) -> Result<&'static str> {
        require_writable_with_path(&spec.name, path, "operator class")?;
        let method = self
            .methods
            .get(&spec.method)
            .filter(|m| m.gist())
            .ok_or_else(|| SqlError::new("0A000", "expected a registered GiST method"))?;
        if method.box_class.is_some() {
            return Err(SqlError::new(
                "42710",
                "duplicate default box operator class",
            ));
        }
        // Accept exactly the native box search strategies. A distance support
        // function would also require ordering operators and recheck handling.
        let matches = spec.operators.len() == 12
            && spec.procedures.len() == 5
            && operator_data::STRATEGIES
                .iter()
                .filter(|s| s[1] == 2593 && s[2] == 603 && s[3] == 603 && s[7] == 0)
                .all(|s| {
                    operator_data::OPERATORS.iter().any(|op| {
                        op.0 == s[5]
                            && spec
                                .operators
                                .get(&s[4])
                                .is_some_and(|symbol| symbol == op.1)
                    })
                })
            && operator_data::PROCEDURES
                .iter()
                .filter(|p| p[1] == 2593 && p[2] == 603 && p[3] == 603 && p[4] != 8)
                .all(|p| spec.procedures.get(&p[4]) == Some(&p[5]));
        if !matches {
            return Err(SqlError::new("0A000", "unsupported GiST box class members"));
        }
        // Reserve consecutive class, family, strategy and support identities.
        let first = self.reserve_relation_oid()?;
        for _ in 0..18 {
            self.reserve_relation_oid()?;
        }
        self.methods.get_mut(&spec.method).unwrap().box_class = Some((spec.name.name, first));
        self.column_catalogs = Default::default();
        Ok("CREATE OPERATOR CLASS")
    }
}
