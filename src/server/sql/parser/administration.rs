use super::*;
use crate::sql::operator::{Action, Command, Options};

#[derive(Clone, Debug)]
pub enum Foreign {
    Wrapper(String, bool),
    Server(String, String),
    Table(RelationName, Vec<(String, Type)>, String),
    Like(RelationName, Box<LikeClause>, String),
    DropWrapper(String, bool),
    DropServer(String, bool),
    DropTable(RelationName),
    DefaultPartition(RelationName, RelationName, String),
}

#[derive(Clone, Debug)]
pub enum CatalogObject {
    Search {
        relation: &'static str,
        label: &'static str,
        tag: &'static str,
    },
    AccessMethod,
    Extension,
    Language,
    OpClass(String),
    OpFamily(String),
    Collation,
}

#[derive(Clone, Debug)]
pub enum Conversion {
    Create {
        name: RelationName,
        source: String,
        destination: String,
        function: RelationName,
        default: bool,
    },
    Drop(RelationName),
}

#[derive(Clone, Debug)]
pub enum Mapping {
    Set {
        tokens: Vec<String>,
        names: Vec<RelationName>,
        add: bool,
    },
    Drop {
        tokens: Vec<String>,
        missing: bool,
    },
    Replace(RelationName, RelationName),
}
#[derive(Clone, Debug)]
pub enum LargeChange {
    Owner(String),
    Comment(Option<String>),
    PublicRead(bool),
}
#[derive(Clone, Debug)]
pub enum Administration {
    Large(u32, LargeChange),
    AlterMapping(RelationName, Box<Mapping>),
    Conversion(Box<Conversion>),
    AlterDictionary(RelationName, Vec<(String, String)>),
    CreateDictionary(RelationName, Vec<(String, String)>),
    CopyConfig(RelationName, RelationName),
    AlterRoutine(Box<function::Alter>),
    DropCatalog(CatalogObject, RelationName, bool),
    Foreign(Box<Foreign>),
    CreateMethod(String, bool, RelationName),
    CreateBoxClass(Box<BoxClass>),
    DefaultInsert(String, bool),
    Grant(Box<crate::sql::operator::Grant>),
    Schema(Box<SchemaCommand>),
    Operator(Box<Command>),
    Comparison(String, Option<(String, Option<String>, Option<String>)>),
    DomainEquality(Type, Option<RelationName>),
    RoleCommand(Box<RoleCommand>),
    CreateRole {
        name: String,
        options: Box<RoleOptions>,
    },
    AlterRole(String, Box<RoleOptions>),
    RenameRole(String, String),
    DropRole(Vec<String>, bool),
    Owner(RelationName, String),
    RangeOwner(Type, String),
    RangeUsage(Type, String, bool),
    CreateDomain(RelationName, Type, Vec<String>, crate::sql::domains::Checks),
    DropDomain(RelationName, bool),
    SecurityLabel(Option<String>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoleOptions {
    pub search_path: Option<Option<String>>,
    pub connections: Option<i32>,
    pub sysid: bool,
    pub memberships: Vec<(String, String)>,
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
    fn drop_cascade(&mut self) -> bool {
        !self.eat("restrict") && self.eat("cascade")
    }
    pub(super) fn foreign_command(
        &mut self,
        create: bool,
        conditional: &mut Option<&'static str>,
    ) -> Result<Statement> {
        let cmd = if self.eat("server") {
            if !create {
                self.drop_condition(conditional, "DROP SERVER")?;
            }
            let name = self.identifier()?;
            if create {
                self.expect("foreign")?;
                self.expect("data")?;
                self.expect("wrapper")?;
                Foreign::Server(name, self.identifier()?)
            } else {
                Foreign::DropServer(name, self.drop_cascade())
            }
        } else {
            self.expect("foreign")?;
            if self.eat("data") {
                self.expect("wrapper")?;
                if create {
                    let name = self.identifier()?;
                    let validated = self.eat("validator");
                    if validated {
                        let function = self.relation_name()?;
                        if function.name != "postgresql_fdw_validator"
                            || function
                                .schema
                                .as_deref()
                                .is_some_and(|s| s != "pg_catalog")
                        {
                            return Err(SqlError::new(
                                "0A000",
                                "unsupported foreign wrapper validator",
                            ));
                        }
                    }
                    Foreign::Wrapper(name, validated)
                } else {
                    self.drop_condition(conditional, "DROP FOREIGN DATA WRAPPER")?;
                    Foreign::DropWrapper(self.identifier()?, self.drop_cascade())
                }
            } else {
                self.expect("table")?;
                if !create {
                    self.drop_condition(conditional, "DROP FOREIGN TABLE")?;
                }
                let name = self.relation_name()?;
                if create && self.eat("partition") {
                    self.expect("of")?;
                    let parent = self.relation_name()?;
                    self.expect("default")?;
                    self.expect("server")?;
                    Foreign::DefaultPartition(name, parent, self.identifier()?)
                } else if create {
                    self.expect("(")?;
                    if self.eat("like") {
                        let mut clause = self.like_clause(0)?;
                        clause.compression = false;
                        clause.storage = false;
                        clause.indexes = false;
                        clause.identity = false;
                        self.expect(")")?;
                        self.expect("server")?;
                        Foreign::Like(name, Box::new(clause), self.identifier()?)
                    } else {
                        let mut cols = Vec::new();
                        if !self.is(")") {
                            loop {
                                let col = self.identifier()?;
                                let ty = self.datatype()?;
                                if !matches!(
                                    ty,
                                    Type::Int2
                                        | Type::Int4
                                        | Type::Int8
                                        | Type::Bool
                                        | Type::Text
                                        | Type::Uuid
                                        | Type::Date
                                ) {
                                    return Err(SqlError::new(
                                        "0A000",
                                        "unsupported foreign column type",
                                    ));
                                }
                                cols.push((col, ty));
                                if !self.eat(",") {
                                    break;
                                }
                            }
                        }
                        self.expect(")")?;
                        self.expect("server")?;
                        Foreign::Table(name, cols, self.identifier()?)
                    }
                } else {
                    Foreign::DropTable(name)
                }
            }
        };
        if !create {
            self.eat("restrict");
        }
        Ok(Administration::Foreign(Box::new(cmd)).statement())
    }
    pub(super) fn gist_box_class(&mut self, name: RelationName) -> Result<Statement> {
        let method = self.identifier()?;
        self.expect("as")?;
        let mut operators = std::collections::BTreeMap::new();
        let mut procedures = std::collections::BTreeMap::new();
        loop {
            let op = self.eat("operator");
            if !op {
                self.expect("function")?;
            }
            let number = u32::try_from(self.sequence_integer()?)
                .map_err(|_| self.fail("invalid class member number"))?;
            let duplicate = if op {
                operators.insert(number, self.operator_name()?).is_some()
            } else {
                let function = self.relation_name()?;
                self.expect("(")?;
                let mut args = vec![];
                loop {
                    args.push(if self.eat("internal") {
                        "2281".to_owned()
                    } else {
                        self.datatype()?.oid().to_string()
                    });
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(")")?;
                let args = args.join(" ");
                let oid = crate::sql::engine::catalog_links::procedure_oid(&function.name, &args)
                    .filter(|_| function.catalog_visible())
                    .ok_or_else(|| {
                        SqlError::new("42883", "unknown operator class support function")
                    })?;
                procedures.insert(number, oid).is_some()
            };
            if duplicate {
                return Err(SqlError::new("42P17", "duplicate operator class member"));
            }
            if !self.eat(",") {
                break;
            }
        }
        Ok(Administration::CreateBoxClass(Box::new(BoxClass {
            name,
            method,
            operators,
            procedures,
        }))
        .statement())
    }
    pub(super) fn operator_name(&mut self) -> Result<String> {
        let mut name = String::new();
        let mut next = None;
        while let Some(Token {
            kind: TokenKind::Symbol(s),
            position,
            ..
        }) = self.tokens.get(self.cursor)
        {
            if next.is_some_and(|n| n != *position)
                || !(s.chars().all(|c| "<>=!|#@~%^&?*".contains(c))
                    || s == "-" && name.chars().any(|c| "!|#@~%^&?".contains(c)))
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
                if slot.replace(v).is_some_and(|old| old != v) {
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
            schema: None,
            warnings: vec![],
        }))
        .statement())
    }
    fn operator_argument(&mut self) -> Result<Type> {
        if self.eat("setof") {
            return Err(SqlError::new(
                "42P13",
                "SETOF type not allowed for operator argument",
            ));
        }
        self.datatype()
    }

    fn operator_types(&mut self) -> Result<[Type; 2]> {
        // PostgreSQL parses the whole signature before looking up either
        // type. Retain unresolved names until both argument slots exist.
        let mut unresolved = None;
        let mut operand = |parser: &mut Self| -> Result<Type> {
            if !parser.at_identifier() {
                return Err(parser.syntax());
            }
            let start = parser.cursor;
            match parser.datatype() {
                Ok(ty) => Ok(ty.base_type()),
                Err(mut error) if matches!(error.code, "42704" | "3F000") => {
                    if error.code == "42704" && parser.is("[") {
                        // All array ranks share one named array type.
                        let name = parser.tokens[start..parser.cursor]
                            .iter()
                            .filter_map(|token| match &token.kind {
                                TokenKind::Word(name) | TokenKind::Quoted(name) => {
                                    Some(name.as_str())
                                }
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join(".");
                        error.message = format!(r#"type "{name}[]" does not exist"#);
                    }
                    while parser.eat("[") {
                        if !parser.eat("]") {
                            return Err(parser.syntax());
                        }
                    }
                    unresolved.get_or_insert(error);
                    Ok(Type::Unknown)
                }
                Err(error) => Err(error),
            }
        };
        let prefix = self.eat("none");
        let left = if prefix {
            Type::Unknown
        } else {
            operand(self)?
        };
        if !prefix && self.is(")") {
            return Err(self
                .fail("missing argument")
                .hint("Use NONE to denote the missing argument of a unary operator."));
        }
        if !self.eat(",") || prefix && self.is("none") {
            return Err(self.syntax());
        }
        let postfix = self.eat("none");
        let right = if postfix {
            Type::Unknown
        } else {
            operand(self)?
        };
        if !self.is(")") {
            return Err(self.syntax());
        }
        if let Some(error) = unresolved {
            return Err(error);
        }
        if postfix {
            return Err(SqlError::new(
                "42601",
                "postfix operators are not supported",
            ));
        }
        Ok([left, right])
    }

    pub(super) fn operator_comment(&mut self) -> Result<Statement> {
        let name = self.operator_name()?;
        self.expect("(")?;
        let args = self.operator_types()?;
        self.expect(")")?;
        self.expect("is")?;
        if !self.eat("null") {
            self.string_literal()?;
        }
        Ok(Administration::Operator(Box::new(Command {
            name,
            schema: None,
            warnings: vec![],
            args,
            action: Action::Comment,
        }))
        .statement())
    }
    pub(super) fn domain_equality(&mut self, create: bool) -> Result<Statement> {
        let schema = if self.at_identifier() {
            let s = self.identifier()?;
            if !self.eat(".") {
                return Err(self.syntax());
            }
            Some(s)
        } else {
            None
        };
        let mut warnings = vec![];
        let pos = self.tokens.get(self.cursor).map_or(1, |t| t.position);
        let symbol = if !create && (self.is("+") || self.is("-") || self.is("/")) {
            self.cursor += 1;
            self.source[pos - 1].to_string()
        } else {
            self.operator_name().map_err(|_| self.syntax())?
        };
        if symbol == "=>" {
            return Err(SqlError::new("42601", "syntax error at or near \"=>\"").at(pos));
        }

        let mut opts = Options::default();
        if !self.eat("(") {
            return Err(self.syntax());
        }
        let (left, right, function) = if create {
            let (mut left, mut right, mut function) = (None, None, None);
            loop {
                let key = self.identifier()?;
                match key.as_str() {
                    "leftarg" if left.is_none() => {
                        self.expect("=")?;
                        left = Some(self.operator_argument()?)
                    }
                    "rightarg" if right.is_none() => {
                        self.expect("=")?;
                        right = Some(self.operator_argument()?)
                    }
                    "function" | "procedure" if function.is_none() => {
                        self.expect("=")?;
                        function = Some(self.relation_name()?)
                    }
                    "sort1" | "sort2" | "ltcmp" | "gtcmp" => opts.merges = Some(true),
                    "negator" | "commutator" | "hashes" | "merges" | "restrict" | "join" => {
                        self.operator_option(&mut opts, &key)?
                    }
                    "leftarg" | "rightarg" | "procedure" | "function" => {
                        return Err(self.fail("repeated operator attribute"));
                    }
                    _ => {
                        if self.eat("=") && self.identifier().is_err() {
                            self.operator_name()?;
                        }
                        warnings.push(key)
                    }
                }
                if !self.eat(",") {
                    break;
                }
            }
            let Some(f) = function else {
                self.expect(")")?;
                return Ok(Administration::Operator(Box::new(Command {
                    name: symbol,
                    schema,
                    warnings,
                    args: [Type::Unknown; 2],
                    action: Action::Invalid,
                }))
                .statement());
            };
            let Some(right) = right else {
                if left.is_none() {
                    return Err(SqlError::new(
                        "42P13",
                        "operator argument types must be specified",
                    ));
                }
                return Err(SqlError::new(
                    "42P13",
                    "operator right argument type must be specified",
                )
                .detail("Postfix operators are not supported."));
            };
            (left.unwrap_or(Type::Unknown), right, Some(f))
        } else {
            let [left, right] = self.operator_types()?;
            (left, right, None)
        };
        self.expect(")")?;
        let bigint = left == Type::Int8
            && right == Type::Int8
            && function.as_ref().is_none_or(|f| {
                matches!(
                    f.name.as_str(),
                    "int8eq" | "int8ne" | "int8lt" | "int8gt" | "int8le" | "int8ge"
                )
            });
        let domain_equality = symbol == "="
            && left == right
            && self
                .enums
                .and_then(|e| e.domain(left.oid() as u32))
                .is_some();
        if !bigint
            && (!create && !domain_equality
                || left == Type::Unknown
                    && right == Type::AnyArray
                    && function.as_ref().is_some_and(|f| f.name == "unnest")
                || (left == Type::Scalar(crate::sql::discovery::Kind::Point)
                    && matches!(right, Type::Base(_)))
                || (matches!(symbol.as_str(), "=" | "<>")
                    && matches!(left, Type::Base(_))
                    && left == right)
                || [left, right].iter().all(|t| {
                    matches!(
                        t,
                        Type::Unknown
                            | Type::Bool
                            | Type::Float4
                            | Type::Float8
                            | Type::Int4
                            | Type::Text
                            | Type::Int8
                            | Type::Enum(_)
                            | Type::Scalar(crate::sql::discovery::Kind::Path)
                    )
                }))
        {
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
                schema,
                warnings,
                args: [left, right],
                action,
            }))
            .statement());
        }
        if schema.is_some()
            || !warnings.is_empty()
            || opts.hashes.is_some()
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
        if !user && !self.eat("group") {
            self.expect("role")?
        }
        let name = self.identifier()?;
        if alter && self.eat("rename") {
            self.expect("to")?;
            return Ok(Administration::RenameRole(name, self.identifier()?).statement());
        }
        if alter && (self.is("set") || self.is("reset")) {
            let reset = self.eat("reset");
            if !reset {
                self.expect("set")?;
            }
            self.expect("search_path")?;
            let value = if reset {
                None
            } else {
                if !self.eat("=") {
                    self.expect("to")?;
                }
                if self.eat("default") {
                    None
                } else {
                    let schema = self.identifier()?;
                    if !schema
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                        || self.is(",")
                    {
                        return Err(SqlError::new(
                            "0A000",
                            "role search_path requires one simple schema name",
                        ));
                    }
                    Some(schema)
                }
            };
            return Ok(Administration::AlterRole(
                name,
                Box::new(RoleOptions {
                    search_path: Some(value),
                    ..RoleOptions::default()
                }),
            )
            .statement());
        }
        let with = self.eat("with");
        let mut options = Box::<RoleOptions>::default();
        while let Some(Token {
            kind: TokenKind::Word(word),
            ..
        }) = self.tokens.get(self.cursor)
        {
            if matches!(
                word.as_str(),
                "connection" | "sysid" | "role" | "in" | "admin"
            ) {
                let key = self.identifier()?;
                match key.as_str() {
                    "connection" => {
                        self.expect("limit")?;
                        let v = self.sequence_integer()?;
                        if !(-1..=i32::MAX as i64).contains(&v) {
                            return Err(SqlError::new("22023", "invalid connection limit"));
                        }
                        if options.connections.replace(v as i32).is_some() {
                            return Err(self.fail("duplicate connection limit"));
                        }
                    }
                    "sysid" if !alter => {
                        self.sequence_integer()?;
                        options.sysid = true
                    }
                    "role" | "in" | "admin" if !alter => {
                        if key == "in" && !self.eat("group") {
                            self.expect("role")?
                        }
                        loop {
                            options.memberships.push((key.clone(), self.identifier()?));
                            if !self.eat(",") {
                                break;
                            }
                        }
                    }
                    _ => return Err(self.fail("invalid role attribute")),
                }
                continue;
            }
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
        if (alter || with) && *options == RoleOptions::default() {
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
    Elements {
        name: String,
        path: String,
        if_not_exists: bool,
        statements: Vec<Statement>,
    },
    Rename(String, String),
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
        let if_not_exists = self.eat("if");
        if if_not_exists {
            self.expect("not")?;
            self.expect("exists")?;
        }
        let name = if self.is("authorization") {
            None
        } else {
            Some(self.identifier()?)
        };
        if !self.eat("authorization") {
            let name = name.unwrap();
            if !if_not_exists && !self.is("create") {
                return Ok(Statement::CreateSchema(name));
            }
            if if_not_exists && self.is("create") {
                return Err(SqlError::new(
                    "0A000",
                    "CREATE SCHEMA IF NOT EXISTS cannot include schema elements",
                )
                .at(self.tokens[self.cursor].position));
            }
            let mut statements = vec![];
            while self.is("create") {
                if statements.len() >= 32 {
                    return Err(SqlError::new("54000", "too many schema elements"));
                }
                self.cursor += 1;
                if !(self.is("table") || self.is("view") || self.is("unique") || self.is("index")) {
                    return Err(self.fail("unsupported schema element"));
                }
                self.cursor -= 1;
                let element = self.statement()?;
                if !matches!(
                    element,
                    Statement::Create(..) | Statement::CreateView(..) | Statement::CreateIndex(..)
                ) {
                    return Err(self.fail("unsupported schema element"));
                }
                statements.push(element);
            }
            return Ok(Administration::Schema(Box::new(SchemaCommand::Elements {
                name,
                path: "public".into(),
                if_not_exists,
                statements,
            }))
            .statement());
        }
        if if_not_exists {
            return Err(self.fail("unsupported schema authorization"));
        }
        let owner = if self.eat("current_role") || self.eat("current_user") {
            None
        } else {
            Some(self.identifier()?)
        };
        if !self.is("create") {
            let owner = owner.ok_or_else(|| self.fail("explicit authorization is required"))?;
            return Ok(RoleCommand::SchemaOwner(
                name.unwrap_or_else(|| owner.clone()),
                owner,
                true,
            )
            .statement());
        }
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

#[derive(Clone, Debug, Default)]
pub struct MemberOptions {
    pub admin: Option<bool>,
    pub inherit: Option<bool>,
    pub set: Option<bool>,
}
#[derive(Clone, Debug)]
pub enum RoleCommand {
    DefaultGrant(String, String, String, bool),
    DropOwned(Vec<String>),
    TableGrant(TableGrant),
    Reassign(String, String),
    SchemaOwner(String, String, bool),
    ViewOwner(RelationName, String),
    AddColumn(RelationName, Vec<(String, Type, bool)>, bool),
    RenameColumn(RelationName, String, String, bool),
    RenameTable(RelationName, String),
    RevokeAll(RelationName),
    Comment(String, Option<String>),
    Grant(String, String, MemberOptions),
    RevokeInherit(String, String),
    Database(String, String, bool, bool),
    CreateDatabase(String),
    AlterDatabase(String, DatabaseChange),
    DropDatabase(String),
}
#[derive(Clone, Debug)]
pub enum DatabaseChange {
    Rename(String),
    Owner(String),
    Space(Option<String>),
    Connections(i32),
}
impl Parser<'_> {
    pub(super) fn create_database(&mut self) -> Result<Statement> {
        let name = self.identifier()?;
        self.eat("with");
        let mut seen = std::collections::BTreeSet::new();
        while let Some(TokenKind::Word(key)) = self.tokens.get(self.cursor).map(|t| &t.kind) {
            let key = key.clone();
            if !seen.insert(key.clone()) {
                return Err(self.fail("conflicting or redundant options"));
            }
            self.cursor += 1;
            self.eat("=");
            let value = match self.tokens.get(self.cursor).map(|t| &t.kind) {
                Some(TokenKind::Quoted(_)) => self.identifier()?,
                _ => self.setting_value(false)?,
            };
            match (key.as_str(), value.to_ascii_lowercase().as_str()) {
                ("encoding", "utf8" | "utf-8")
                | ("lc_collate" | "lc_ctype", "c")
                | ("template", "template0") => (),
                _ => {
                    return Err(SqlError::new(
                        "0A000",
                        format!("unsupported database option {key}"),
                    ));
                }
            }
        }
        Ok(RoleCommand::CreateDatabase(name).statement())
    }
    pub(super) fn alter_database(&mut self) -> Result<Statement> {
        let name = self.identifier()?;
        let change = if self.eat("rename") {
            self.expect("to")?;
            DatabaseChange::Rename(self.identifier()?)
        } else if self.eat("owner") {
            self.expect("to")?;
            DatabaseChange::Owner(self.identifier()?)
        } else if self.eat("set") {
            self.expect("tablespace")?;
            DatabaseChange::Space(Some(self.identifier()?))
        } else if self.eat("reset") {
            self.expect("tablespace")?;
            DatabaseChange::Space(None)
        } else {
            self.eat("with");
            if !self.eat("connection_limit") {
                self.expect("connection")?;
                self.expect("limit")?;
            }
            self.eat("=");
            let count = self
                .setting_value(false)?
                .parse::<i32>()
                .ok()
                .filter(|n| *n >= -1)
                .ok_or_else(|| SqlError::new("22023", "invalid connection limit"))?;
            DatabaseChange::Connections(count)
        };
        Ok(RoleCommand::AlterDatabase(name, change).statement())
    }
}
impl RoleCommand {
    pub(super) fn statement(self) -> Statement {
        Administration::RoleCommand(Box::new(self)).statement()
    }
}
impl Parser<'_> {
    pub(super) fn role_grant(&mut self, grant: bool) -> Result<Statement> {
        if !grant {
            self.expect("inherit")?;
            self.expect("option")?;
            self.expect("for")?
        }
        let role = self.identifier()?;
        self.expect(if grant { "to" } else { "from" })?;
        let member = self.identifier()?;
        if !grant {
            return Ok(RoleCommand::RevokeInherit(role, member).statement());
        }
        let mut opts = MemberOptions::default();
        if self.eat("with") {
            loop {
                let target = if self.eat("admin") {
                    &mut opts.admin
                } else if self.eat("inherit") {
                    &mut opts.inherit
                } else {
                    self.expect("set")?;
                    &mut opts.set
                };
                *target = Some(if self.eat("option") || self.eat("true") {
                    true
                } else {
                    self.expect("false")?;
                    false
                });
                if !self.eat(",") {
                    break;
                }
            }
        }
        Ok(RoleCommand::Grant(role, member, opts).statement())
    }
}

#[derive(Clone, Debug)]
pub struct TableGrant {
    pub columns: Vec<String>,
    pub name: RelationName,
    pub roles: Vec<String>,
    pub rights: u8,
    pub grant: bool,
    pub option: bool,
}

impl Parser<'_> {
    pub(super) fn table_grant(&mut self, grant: bool) -> Result<Option<Statement>> {
        let start = self.cursor;
        let mut rights = 0;
        const NAMES: [&str; 8] = [
            "insert",
            "select",
            "update",
            "delete",
            "truncate",
            "references",
            "trigger",
            "maintain",
        ];
        if self.eat("all") {
            self.eat("privileges");
            rights = u8::MAX;
        } else {
            loop {
                let Some(index) = NAMES.iter().position(|word| self.eat(word)) else {
                    self.cursor = start;
                    return Ok(None);
                };
                rights |= 1 << index;
                if !self.eat(",") {
                    break;
                }
            }
        }
        let mut columns = Vec::new();
        if rights == 2 && self.eat("(") {
            loop {
                columns.push(self.identifier()?);
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        if !self.eat("on")
            || self.is("schema")
            || self.is("database")
            || self.is("type")
            || self.is("function")
        {
            self.cursor = start;
            return Ok(None);
        }
        self.eat("table");
        let name = self.relation_name()?;
        self.expect(if grant { "to" } else { "from" })?;
        if self.is("public") || self.is("current_user") {
            self.cursor = start;
            return Ok(None);
        }
        let mut roles = Vec::new();
        loop {
            self.eat("group");
            roles.push(self.identifier()?);
            if !self.eat(",") {
                break;
            }
        }
        let option = grant && self.eat("with");
        if option {
            self.expect("grant")?;
            self.expect("option")?;
        }
        if !grant {
            self.eat("restrict");
        }
        Ok(Some(
            RoleCommand::TableGrant(TableGrant {
                columns,
                name,
                roles,
                rights,
                grant,
                option,
            })
            .statement(),
        ))
    }
}

#[derive(Clone, Debug)]
pub struct BoxClass {
    pub name: RelationName,
    pub method: String,
    pub operators: std::collections::BTreeMap<u32, String>,
    pub procedures: std::collections::BTreeMap<u32, u32>,
}
