use super::*;

#[derive(Clone, Debug)]
pub enum Administration {
    Comparison(String, Option<(String, Option<String>, Option<String>)>),
    DomainEquality(Type, Option<RelationName>),
    CreateRole {
        name: String,
        login: bool,
        create_role: bool,
    },
    DropRole(String, bool),
    Owner(RelationName, String),
    CreateDomain(RelationName, Type),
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
        loop {
            let (slot, value) = if self.eat("login") {
                (&mut login, true)
            } else if self.eat("nologin") {
                (&mut login, false)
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
        if with && login.is_none() && create_role.is_none() {
            return Err(self.fail("expected role option"));
        }
        Ok(Administration::CreateRole {
            name,
            login: login.unwrap_or(user),
            create_role: create_role.unwrap_or(false),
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
