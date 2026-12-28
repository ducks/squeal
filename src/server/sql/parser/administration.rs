use super::*;
use crate::sql::operator::{Action, Command, Options};

#[derive(Clone, Debug)]
pub enum Administration {
    Schema(Box<SchemaCommand>),
    Operator(Box<Command>),
    Comparison(String, Option<(String, Option<String>, Option<String>)>),
    DomainEquality(Type, Option<RelationName>),
    CreateRole { name: String, options: RoleOptions },
    AlterRole(String, RoleOptions),
    RenameRole(String, String),
    DropRole(String, bool),
    Owner(RelationName, String),
    CreateDomain(RelationName, Type, Vec<String>),
    DropDomain(RelationName),
    SecurityLabel(Option<String>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoleOptions {
    pub password: Option<Option<crate::sql::password::Input>>,
    pub login: Option<bool>,
    pub create_role: Option<bool>,
    pub superuser: Option<bool>,
    pub inherit: Option<bool>,
    pub create_db: Option<bool>,
    pub replication: Option<bool>,
    pub bypass_rls: Option<bool>,
}

impl Administration {
    pub(super) fn statement(self) -> Statement {
        Statement::Administration(self, "postgres".into())
    }
}

impl Parser<'_> {
    pub(super) fn operator_name(&mut self) -> Result<String> {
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
    fn operator_option(&mut self, opts: &mut Options, key: &str) -> Result<()> {
        let flag = matches!(key, "hashes" | "merges");
        let value = self.eat("=");
        if !flag && !value {
            return Err(self.fail("operator option requires a value"));
        }
        match key {
            "commutator" if opts.commutator.is_none() => {
                opts.commutator = Some(self.operator_name()?)
            }
            "negator" if opts.negator.is_none() => opts.negator = Some(self.operator_name()?),
            "hashes" | "merges" => {
                let slot = if key == "hashes" {
                    &mut opts.hashes
                } else {
                    &mut opts.merges
                };
                let v = if !value || self.eat("true") {
                    true
                } else {
                    self.expect("false")?;
                    false
                };
                if slot.replace(v).is_some() {
                    return Err(self.fail("repeated operator option"));
                }
            }
            "restrict" if opts.restrict.is_none() => opts.restrict = Some(self.identifier()?),
            "join" if opts.join.is_none() => opts.join = Some(self.identifier()?),
            _ => {
                return Err(SqlError::new(
                    "42601",
                    format!("operator attribute \"{key}\" not recognized"),
                ));
            }
        }
        Ok(())
    }
    pub(super) fn alter_operator(&mut self) -> Result<Statement> {
        let name = self.operator_name()?;
        self.expect("(")?;
        let left = self.datatype()?;
        self.expect(",")?;
        let right = self.datatype()?;
        self.expect(")")?;
        self.expect("set")?;
        self.expect("(")?;
        let mut opts = Options::default();
        loop {
            let key = self.identifier()?;
            self.operator_option(&mut opts, &key)?;
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        Ok(Administration::Operator(Box::new(Command {
            name,
            args: [left, right],
            action: Action::Alter(opts),
        }))
        .statement())
    }
    pub(super) fn domain_equality(&mut self, create: bool) -> Result<Statement> {
        let symbol = self.operator_name()?;
        let mut opts = Options::default();
        self.expect("(")?;
        let (left, right, function) = if create {
            let (mut left, mut right, mut function) = (None, None, None);
            loop {
                let key = self.identifier()?;
                match key.as_str() {
                    "leftarg" if left.is_none() => {
                        self.expect("=")?;
                        left = Some(self.datatype()?)
                    }
                    "rightarg" if right.is_none() => {
                        self.expect("=")?;
                        right = Some(self.datatype()?)
                    }
                    "function" | "procedure" if function.is_none() => {
                        self.expect("=")?;
                        function = Some(self.relation_name()?)
                    }
                    _ => self.operator_option(&mut opts, &key)?,
                }
                if !self.eat(",") {
                    break;
                }
            }
            let (Some(left), Some(right), Some(function)) = (left, right, function) else {
                return Err(self.fail("incomplete binary operator"));
            };
            (left, right, Some(function))
        } else {
            let left = self.datatype()?;
            self.expect(",")?;
            (left, self.datatype()?, None)
        };
        self.expect(")")?;
        if [left, right].iter().all(|t| {
            matches!(
                t,
                Type::Bool | Type::Float4 | Type::Float8 | Type::Int4 | Type::Text
            )
        }) {
            let action = if let Some(f) = function {
                if f.schema.as_deref().is_some_and(|n| n != "public") {
                    return Err(self.fail("expected public function"));
                }
                Action::Create(f.name, opts)
            } else {
                Action::Drop
            };
            return Ok(Administration::Operator(Box::new(Command {
                name: symbol,
                args: [left, right],
                action,
            }))
            .statement());
        }
        if opts.hashes.is_some()
            || opts.merges.is_some()
            || opts.join.is_some()
            || opts.restrict.is_some()
        {
            return Err(self.fail("unsupported operator attributes"));
        }
        let Options {
            commutator,
            negator,
            ..
        } = opts;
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

    pub(super) fn role_statement(&mut self, alter: bool) -> Result<Statement> {
        let user = self.eat("user");
        if !user {
            self.expect("role")?
        }
        let name = self.identifier()?;
        if alter && self.eat("rename") {
            self.expect("to")?;
            return Ok(Administration::RenameRole(name, self.identifier()?).statement());
        }
        let with = self.eat("with");
        let mut options = RoleOptions::default();
        while let Some(Token {
            kind: TokenKind::Word(word),
            ..
        }) = self.tokens.get(self.cursor)
        {
            if matches!(word.as_str(), "password" | "encrypted") {
                self.eat("encrypted");
                self.expect("password")?;
                if options.password.is_some() {
                    return Err(self.fail("conflicting or redundant options"));
                }
                options.password = Some(if self.eat("null") {
                    None
                } else {
                    Some(crate::sql::password::Input(self.string_literal()?))
                });
                continue;
            }
            let positive = !word.starts_with("no");
            let slot = match word.strip_prefix("no").unwrap_or(word) {
                "login" => &mut options.login,
                "createrole" => &mut options.create_role,
                "superuser" => &mut options.superuser,
                "inherit" => &mut options.inherit,
                "createdb" => &mut options.create_db,
                "replication" => &mut options.replication,
                "bypassrls" => &mut options.bypass_rls,
                _ => break,
            };

            if slot.replace(positive).is_some() {
                return Err(self.fail("conflicting or redundant options"));
            }
            self.cursor += 1;
        }
        if (alter || with) && options == RoleOptions::default() {
            return Err(self.fail("expected role option"));
        }
        Ok(if alter {
            Administration::AlterRole(name, options)
        } else {
            options.login.get_or_insert(user);
            Administration::CreateRole { name, options }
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
