use super::*;

#[derive(Clone, Debug)]
pub enum Administration {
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
