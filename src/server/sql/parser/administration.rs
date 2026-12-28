use super::*;

#[derive(Clone, Debug)]
pub enum Administration {
    Schema(Box<SchemaCommand>),
    Comparison(String, Option<(String, Option<String>, Option<String>)>),
    DomainEquality(Type, Option<RelationName>),
    CreateRole {
        name: String,
        login: bool,
        create_role: bool,
        superuser: bool,
    },
    DropRole(String, bool),
    Owner(RelationName, String),
    CreateDomain(RelationName, Type, Vec<String>),
    DropDomain(RelationName),
    SecurityLabel(Option<String>),
}

impl Administration {
    pub(super) fn statement(self) -> Statement {
        Statement::Administration(self, "postgres".into())
    }
}

impl Parser<'_> {
    fn operator_name(&mut self) -> Result<String> {
        let mut name = String::new();
        let mut next = None;
        while let Some(Token {
            kind: TokenKind::Symbol(s),
            position,
        }) = self.tokens.get(self.cursor)
        {
            if next.is_some_and(|n| n != *position)
                || !s.chars().all(|c| "<>=!|#@~%^&?".contains(c))
            {
                break;
            }
            next = Some(position + s.len());
            name.push_str(s);
            self.cursor += 1;
        }
        if name.is_empty() || name.len() > 63 {
            return Err(self.fail("invalid operator name"));
        }
        Ok(name)
    }
    pub(super) fn domain_equality(&mut self, create: bool) -> Result<Statement> {
        let symbol = self.operator_name()?;
        let (mut commutator, mut negator) = (None, None);
        self.expect("(")?;
        let (left, right, function) = if create {
            let (mut left, mut right, mut function) = (None, None, None);
            loop {
                let key = self.identifier()?;
                self.expect("=")?;
                match key.as_str() {
                    "commutator" if commutator.is_none() => {
                        commutator = Some(self.operator_name()?)
                    }
                    "negator" if negator.is_none() => negator = Some(self.operator_name()?),
                    "leftarg" if left.is_none() => left = Some(self.datatype()?),
                    "rightarg" if right.is_none() => right = Some(self.datatype()?),
                    "procedure" | "function" if function.is_none() => {
                        function = Some(self.relation_name()?)
                    }
                    _ => return Err(self.fail("unsupported or repeated operator option")),
                }
                if !self.eat(",") {
                    break;
                }
            }
            let (Some(left), Some(right), Some(function)) = (left, right, function) else {
                return Err(self.fail("incomplete equality operator"));
            };
            (left, right, Some(function))
        } else {
            let left = self.datatype()?;
            self.expect(",")?;
            (left, self.datatype()?, None)
        };
        self.expect(")")?;
        if left == Type::Int8 && right == Type::Int8 {
            if function
                .as_ref()
                .and_then(|n| n.schema.as_deref())
                .is_some_and(|s| s != "pg_catalog")
            {
                return Err(self.fail("expected builtin comparison"));
            }
            return Ok(Administration::Comparison(
                symbol,
                function.map(|n| (n.name, commutator, negator)),
            )
            .statement());
        }
        if symbol != "="
            || commutator.is_some()
            || negator.is_some()
            || left != right
            || self
                .enums
                .and_then(|e| e.domain(left.oid() as u32))
                .is_none()
        {
            return Err(SqlError::new(
                "0A000",
                "operator requires matching user domains",
            ));
        }
        Ok(Administration::DomainEquality(left, function).statement())
    }

    pub(super) fn create_role(&mut self) -> Result<Statement> {
        let user = self.eat("user");
        if !user {
            self.expect("role")?;
        }
        let name = self.identifier()?;
        let with = self.eat("with");
        let mut login = None;
        let mut create_role = None;
        let mut superuser = None;
        loop {
            let (slot, value) = if self.eat("login") {
                (&mut login, true)
            } else if self.eat("nologin") {
                (&mut login, false)
            } else if self.eat("superuser") {
                (&mut superuser, true)
            } else if self.eat("nosuperuser") {
                (&mut superuser, false)
            } else if self.eat("createrole") {
                (&mut create_role, true)
            } else if self.eat("nocreaterole") {
                (&mut create_role, false)
            } else {
                break;
            };
            if slot.replace(value).is_some() {
                return Err(self.fail("conflicting or redundant options"));
            }
        }
        if with && login.is_none() && create_role.is_none() && superuser.is_none() {
            return Err(self.fail("expected role option"));
        }
        Ok(Administration::CreateRole {
            name,
            login: login.unwrap_or(user),
            create_role: create_role.unwrap_or(false),
            superuser: superuser.unwrap_or(false),
        }
        .statement())
    }

    pub(super) fn security_label(&mut self) -> Result<Statement> {
        self.expect("label")?;
        let provider = if self.eat("for") {
            Some(if self.at_identifier() {
                self.identifier()?
            } else {
                self.string_literal()?
            })
        } else {
            None
        };
        self.expect("on")?;
        if self.eat("role") {
            self.identifier()?;
        } else if self.eat("table")
            || self.eat("view")
            || self.eat("sequence")
            || self.eat("domain")
            || self.eat("type")
        {
            self.relation_name()?;
        } else {
            return Err(SqlError::new(
                "0A000",
                "unsupported security label object type",
            ));
        }
        self.expect("is")?;
        if !self.eat("null") {
            self.string_literal()?;
        }
        // Provider selection precedes all target lookup and label interpretation.
        Ok(Administration::SecurityLabel(provider).statement())
    }
}

#[derive(Clone, Debug)]
pub enum SchemaCommand {
    Create {
        name: Option<String>,
        owner: Option<String>,
        relation: RelationName,
        columns: Vec<(String, Type)>,
    },
    Drop(String, bool),
}
impl Parser<'_> {
    pub(super) fn schema_definition(&mut self) -> Result<Statement> {
        if self.is("if") {
            return Err(self.fail("unsupported schema option"));
        }
        let name = if self.is("authorization") {
            None
        } else {
            Some(self.identifier()?)
        };
        if !self.eat("authorization") {
            return Ok(Statement::CreateSchema(name.unwrap()));
        }
        let owner = if self.eat("current_role") || self.eat("current_user") {
            None
        } else {
            Some(self.identifier()?)
        };
        self.expect("create")?;
        let table = self.eat("table");
        if self.eat("index") {
            if !self.is("on") {
                self.identifier()?;
            }
            self.expect("on")?;
        } else if self.eat("trigger") {
            self.identifier()?;
            if !(self.eat("before") || self.eat("after")) {
                return Err(self.fail("expected trigger timing"));
            }
            self.identifier()?;
            self.expect("on")?;
        } else if !(table || self.eat("view") || self.eat("sequence")) {
            return Err(self.fail("unsupported schema element"));
        }
        let relation = self.relation_name()?;
        let mut columns = Vec::new();
        if table {
            self.expect("(")?;
            loop {
                let field = self.identifier()?;
                if columns.iter().any(|(n, _)| n == &field) {
                    return Err(SqlError::new("42701", "duplicate column name"));
                }
                let ty = self.datatype()?;
                if !matches!(
                    ty,
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Text | Type::Bool
                ) || columns.len() >= 64
                {
                    return Err(self.fail("unsupported schema table column"));
                }
                columns.push((field, ty));
                if !self.eat(",") {
                    break;
                }
            }
            self.expect(")")?;
        } else {
            // Unsupported elements still have to pass the namespace check.
            while self.cursor < self.tokens.len() && !self.is(";") {
                self.cursor += 1;
            }
        }
        Ok(Administration::Schema(Box::new(SchemaCommand::Create {
            name,
            owner,
            relation,
            columns,
        }))
        .statement())
    }
}
