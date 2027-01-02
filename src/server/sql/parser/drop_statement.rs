use super::administration::CatalogObject;
use super::*;

impl Parser<'_> {
    pub(super) fn drop_statement(&mut self) -> Result<Statement> {
        let mut conditional = None;
        let mut target = match self.drop_target(&mut conditional) {
            Err(error)
                if self.enums.is_some()
                    && matches!(error.code, "42704" | "3F000")
                    && matches!(
                        conditional,
                        Some(
                            "DROP FUNCTION"
                                | "DROP PROCEDURE"
                                | "DROP ROUTINE"
                                | "DROP AGGREGATE"
                                | "DROP OPERATOR"
                        )
                    ) =>
            {
                // Type lookup consumed the name. Validate the rest of the
                // signature before deciding that the target cannot exist.
                self.expect(")")?;
                self.eat("restrict");
                Statement::UnresolvedDrop(Box::new(error))
            }
            result => result?,
        };
        let Some(tag) = conditional else {
            return Ok(target);
        };
        if let Statement::Drop(names, _, if_exists) = &mut target
            && names.len() > 1
        {
            *if_exists = true;
        }
        if matches!(&target,Statement::DropRoutine(_, names) if names.len()!=1) {
            return Err(SqlError::new(
                "0A000",
                "multiple conditional drop targets are unsupported",
            ));
        }
        Ok(Statement::ConditionalDrop(Box::new(target), tag))
    }
    pub(super) fn drop_condition(
        &mut self,
        slot: &mut Option<&'static str>,
        tag: &'static str,
    ) -> Result<()> {
        if self.eat("if") {
            self.expect("exists")?;
            *slot = Some(tag);
        }
        Ok(())
    }
    fn drop_target(&mut self, conditional: &mut Option<&'static str>) -> Result<Statement> {
        if self.eat("text") {
            self.expect("search")?;
            let (relation, label, tag) = if self.eat("parser") {
                (
                    "pg_ts_parser",
                    "text search parser",
                    "DROP TEXT SEARCH PARSER",
                )
            } else if self.eat("template") {
                (
                    "pg_ts_template",
                    "text search template",
                    "DROP TEXT SEARCH TEMPLATE",
                )
            } else if self.eat("dictionary") {
                (
                    "pg_ts_dict",
                    "text search dictionary",
                    "DROP TEXT SEARCH DICTIONARY",
                )
            } else {
                self.expect("configuration")?;
                (
                    "pg_ts_config",
                    "text search configuration",
                    "DROP TEXT SEARCH CONFIGURATION",
                )
            };
            self.drop_condition(conditional, tag)?;
            return Ok(Administration::DropCatalog(
                CatalogObject::Search {
                    relation,
                    label,
                    tag,
                },
                self.relation_name()?,
                conditional.take().is_some(),
            )
            .statement());
        }
        let global = if self.eat("access") {
            self.expect("method")?;
            Some(CatalogObject::AccessMethod)
        } else if self.eat("extension") {
            Some(CatalogObject::Extension)
        } else if self.eat("language") {
            Some(CatalogObject::Language)
        } else {
            None
        };
        if let Some(object) = global {
            let missing = self.eat("if");
            if missing {
                self.expect("exists")?;
            }
            let name = RelationName::new(None, self.identifier()?);
            self.eat("restrict");
            return Ok(Administration::DropCatalog(object, name, missing).statement());
        }
        if self.is("server") || self.is("foreign") {
            return self.foreign_command(false, conditional);
        }
        if self.eat("database") {
            self.drop_condition(conditional, "DROP DATABASE")?;
            let name = self.identifier()?;
            // Catalog-only databases have no backends to disconnect.
            if self.eat("with") || self.is("(") {
                self.expect("(")?;
                self.expect("force")?;
                self.expect(")")?;
            }
            return Ok(RoleCommand::DropDatabase(name).statement());
        }
        if self.eat("owned") {
            self.expect("by")?;
            let mut roles = vec![self.identifier()?];
            while self.eat(",") {
                roles.push(self.identifier()?);
            }
            self.eat("restrict");
            return Ok(RoleCommand::DropOwned(roles).statement());
        }
        if self.eat("materialized") {
            self.expect("view")?;
            self.drop_condition(conditional, "DROP MATERIALIZED VIEW")?;
            return Ok(Statement::Materialized(
                self.relation_name()?,
                Materialize::Drop,
            ));
        }
        if self.eat("schema") {
            self.drop_condition(conditional, "DROP SCHEMA")?;
            let name = self.identifier()?;
            let cascade = self.eat("cascade");
            if !cascade {
                self.eat("restrict");
            }
            return Ok(
                Administration::Schema(Box::new(SchemaCommand::Drop(name, cascade))).statement(),
            );
        }
        if self.eat("event") {
            return self.login_trigger("drop");
        }
        if self.eat("role") || self.eat("user") || self.eat("group") {
            let missing_ok = self.eat("if");
            if missing_ok {
                self.expect("exists")?;
            }
            let mut names = vec![self.identifier()?];
            while self.eat(",") {
                let name = self.identifier()?;
                if names.len() >= 1024 {
                    return Err(SqlError::new("54000", "too many DROP ROLE targets"));
                }
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            return Ok(Administration::DropRole(names, missing_ok).statement());
        }
        if self.eat("conversion") {
            self.drop_condition(conditional, "DROP CONVERSION")?;
            let name = self.relation_name()?;
            if !self.eat("restrict") {
                self.eat("cascade");
            }
            return Ok(
                Administration::Conversion(Box::new(administration::Conversion::Drop(name)))
                    .statement(),
            );
        }
        if self.eat("domain") {
            self.drop_condition(conditional, "DROP DOMAIN")?;
            let name = self.relation_name()?;
            let cascade = self.eat("cascade");
            if !cascade {
                self.eat("restrict");
            }
            return Ok(Administration::DropDomain(name, cascade).statement());
        }
        if self.eat("operator") {
            if self.is("class") || self.is("family") {
                let class = self.eat("class");
                if !class {
                    self.expect("family")?;
                }
                let missing = self.eat("if");
                if missing {
                    self.expect("exists")?;
                }
                let name = self.relation_name()?;
                self.expect("using")?;
                let method = self.identifier()?;
                self.eat("restrict");
                let kind = if class {
                    CatalogObject::OpClass(method)
                } else {
                    CatalogObject::OpFamily(method)
                };
                return Ok(Administration::DropCatalog(kind, name, missing).statement());
            }
            self.drop_condition(conditional, "DROP OPERATOR")?;
            return self.domain_equality(false);
        }
        if self.eat("tablespace") {
            return Ok(Statement::DropTablespace(self.identifier()?));
        }
        if self.eat("collation") {
            self.drop_condition(conditional, "DROP COLLATION")?;
            let name = self.relation_name()?;
            if name.schema.as_deref().is_some_and(|n| n != "public") {
                return Ok(Administration::DropCatalog(
                    CatalogObject::Collation,
                    name,
                    conditional.take().is_some(),
                )
                .statement());
            }
            return Ok(Statement::Collation(name.name, None));
        }
        if self.eat("rule") {
            self.drop_condition(conditional, "DROP RULE")?;
            let name = self.identifier()?;
            self.expect("on")?;
            return Ok(Statement::WriteRule(name, self.relation_name()?, None));
        }
        if self.eat("trigger") {
            self.drop_condition(conditional, "DROP TRIGGER")?;
            let name = self.identifier()?;
            self.expect("on")?;
            let table = self.relation_name()?;
            self.eat("restrict");
            return Ok(Statement::DropTrigger(name, table));
        }
        if self.eat("index") {
            let concurrently = self.eat("concurrently");
            self.drop_condition(conditional, "DROP INDEX")?;
            let mut names = vec![self.relation_name()?];
            while self.eat(",") {
                if concurrently {
                    return Err(SqlError::new(
                        "0A000",
                        "DROP INDEX CONCURRENTLY does not support dropping multiple objects",
                    ));
                }
                if conditional.is_some() {
                    return Err(SqlError::new(
                        "0A000",
                        "conditional index drops require one target",
                    ));
                }
                names.push(self.relation_name()?);
            }
            if concurrently && self.eat("cascade") {
                return Err(SqlError::new(
                    "0A000",
                    "DROP INDEX CONCURRENTLY does not support CASCADE",
                ));
            }
            self.eat("restrict");
            return Ok(Statement::DropIndex(names, concurrently));
        }
        if self.eat("view") {
            self.drop_condition(conditional, "DROP VIEW")?;
            let name = self.relation_name()?;
            let cascade = self.eat("cascade");
            if !cascade {
                self.eat("restrict");
            }
            return Ok(Statement::DropView(name, cascade));
        }
        if self.eat("aggregate") {
            self.drop_condition(conditional, "DROP AGGREGATE")?;
            return self.drop_aggregate();
        }
        if self.is("function") || self.is("procedure") || self.is("routine") {
            let kind = if self.eat("function") {
                RoutineKind::Function
            } else if self.eat("procedure") {
                RoutineKind::Procedure
            } else {
                self.expect("routine")?;
                RoutineKind::Routine
            };
            self.drop_condition(conditional, kind.drop_tag())?;
            let mut functions = Vec::new();
            loop {
                let name = self.relation_name()?;
                let mut include_outputs = kind != RoutineKind::Function;
                let types = if include_outputs && self.eat("(") {
                    let mut types = Vec::new();
                    let mut count = 0;
                    if !self.eat(")") {
                        loop {
                            if count == crate::sql::routines::MAX_ARGS {
                                return Err(SqlError::new("54000", "too many routine arguments"));
                            }
                            count += 1;
                            let out = self.eat("out");
                            if out || self.eat("in") || self.eat("inout") {
                                include_outputs = false;
                            }
                            let ty = self.argument_type(false, false)?;
                            if !out {
                                types.push(ty);
                            }
                            if self.eat(")") {
                                break;
                            }
                            self.expect(",")?;
                        }
                    }
                    include_outputs &= !types.is_empty();
                    Some(types)
                } else if self.is("(") {
                    Some(
                        self.function_arguments()?
                            .into_iter()
                            .map(|(_, ty)| ty)
                            .collect(),
                    )
                } else {
                    None
                };
                if kind == RoutineKind::Function && functions.is_empty() && self.eat("cascade") {
                    return Ok(Statement::CastDdl(Box::new(
                        crate::sql::base::Ddl::DropFunction(name, types),
                    )));
                }
                functions.push(RoutineTarget {
                    name,
                    inputs: types,
                    include_outputs,
                });
                if !self.eat(",") {
                    break;
                }
            }
            self.eat("restrict");
            return Ok(Statement::DropRoutine(kind, functions));
        }
        if self.eat("cast") {
            self.drop_condition(conditional, "DROP CAST")?;
            if conditional.is_some() && self.enums.is_some() {
                self.expect("(")?;
                let from = self.datatype();
                self.expect("as")?;
                let to = self.datatype();
                self.expect(")")?;
                self.eat("restrict");
                for operand in [&from, &to] {
                    if let Err(e) = operand {
                        if matches!(e.code, "42704" | "3F000") {
                            return Ok(Statement::UnresolvedDrop(Box::new(e.clone())));
                        }
                        return Err(e.clone());
                    }
                }
                return Ok(Statement::CastDdl(Box::new(crate::sql::base::Ddl::Drop(
                    from?, to?,
                ))));
            }
            return self.cast_ddl(true);
        }
        if self.eat("type") {
            self.drop_condition(conditional, "DROP TYPE")?;

            let name = self.relation_name()?;
            if name.schema.as_deref() != Some("pg_temp")
                && !self.enums.is_some_and(|types| {
                    types
                        .resolve(name.schema.as_deref(), &name.name)
                        .is_some_and(|id| {
                            types.base.types.contains_key(&id)
                                || types.base.composites.contains_key(&id)
                        })
                })
            {
                self.eat("restrict");
                return Ok(Statement::ChangeEnum(name, EnumChange::Drop));
            }
            let cascade = self.eat("cascade");
            if !cascade {
                self.eat("restrict");
            }
            return Ok(Statement::CastDdl(Box::new(
                crate::sql::base::Ddl::DropType(name, cascade),
            )));
        }
        if self.eat("sequence") {
            self.drop_condition(conditional, "DROP SEQUENCE")?;

            return Ok(Statement::DropSequence(self.relation_name()?));
        }
        self.expect("table")?;
        self.drop_condition(conditional, "DROP TABLE")?;
        let mut names = vec![self.relation_name()?];
        while self.eat(",") {
            if names.len() >= 1024 {
                return Err(SqlError::new("54000", "too many DROP TABLE targets"));
            }
            names.push(self.relation_name()?);
        }
        let cascade = self.eat("cascade");
        if !cascade {
            self.eat("restrict");
        }
        Ok(Statement::Drop(names, cascade, false))
    }
}

pub(in crate::sql) fn missing_target(tag: &str, code: &str) -> bool {
    match code {
        "3F000" => true,
        "3D000" => tag == "DROP DATABASE",
        "42P01" => matches!(
            tag,
            "DROP TABLE"
                | "DROP MATERIALIZED VIEW"
                | "DROP FOREIGN TABLE"
                | "DROP VIEW"
                | "DROP INDEX"
                | "DROP SEQUENCE"
                | "DROP RULE"
                | "DROP TRIGGER"
        ),
        "42704" => matches!(
            tag,
            "DROP OPERATOR"
                | "DROP FUNCTION"
                | "DROP PROCEDURE"
                | "DROP ROUTINE"
                | "DROP AGGREGATE"
                | "DROP TYPE"
                | "DROP FOREIGN DATA WRAPPER"
                | "DROP SERVER"
                | "DROP CAST"
                | "DROP CONVERSION"
                | "DROP DOMAIN"
                | "DROP INDEX"
                | "DROP RULE"
                | "DROP TRIGGER"
                | "DROP COLLATION"
        ),
        "42883" => matches!(
            tag,
            "DROP FUNCTION"
                | "DROP PROCEDURE"
                | "DROP ROUTINE"
                | "DROP AGGREGATE"
                | "DROP OPERATOR"
        ),
        _ => false,
    }
}
pub(in crate::sql) fn missing_signature(stmt: &Statement) -> Option<String> {
    let (kind, name, types) = match stmt {
        Statement::Administration(Administration::Operator(op), _) => {
            return Some(format!("operator {}", op.name));
        }
        Statement::Administration(Administration::Comparison(name, _), _) => {
            return Some(format!("operator {name}"));
        }
        Statement::DropRoutine(kind, v) => (
            kind.name(),
            &v[0].name,
            v[0].inputs.as_deref().unwrap_or_default(),
        ),
        Statement::AggregateDdl(d) => {
            let aggregate::Ddl::Drop(name, args) = d.as_ref() else {
                return None;
            };
            ("aggregate", name, args.as_slice())
        }
        _ => return None,
    };
    let args = types
        .iter()
        .map(|t| {
            let (base, suffix) = match t {
                Type::Array(e) => (e.ty(), "[]"),
                _ => (*t, ""),
            };
            let prefix = match base.name() {
                "int2" | "int4" | "int8" | "bool" | "float4" | "float8" => "pg_catalog.",
                _ => "",
            };
            format!("{prefix}{}{suffix}", base.name())
        })
        .collect::<Vec<_>>()
        .join(",");
    Some(format!("{kind} {name}({args})"))
}
