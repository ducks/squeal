use super::*;

#[derive(Clone, Debug)]
pub(crate) struct LikeClause {
    pub source: RelationName,
    pub position: usize,
    pub after: usize,
    pub defaults: bool,
    pub constraints: bool,
    pub indexes: bool,
    pub comments: bool,
    pub identity: bool,
    pub generated: bool,
    pub compression: bool,
    pub storage: bool,
    pub statistics: bool,
}

impl Parser<'_> {
    pub(super) fn like_clause(&mut self, after: usize) -> Result<LikeClause> {
        let position = self
            .tokens
            .get(self.cursor)
            .ok_or_else(|| self.fail("expected LIKE source"))?
            .position;
        let mut clause = LikeClause {
            source: self.relation_name()?,
            position,
            after,
            defaults: false,
            constraints: false,
            indexes: false,
            comments: false,
            identity: false,
            generated: false,
            compression: false,
            storage: false,
            statistics: false,
        };
        while self.is("including") || self.is("excluding") {
            let include = self.eat("including");
            if !include {
                self.expect("excluding")?;
            }
            if self.eat("defaults") {
                clause.defaults = include;
            } else if self.eat("constraints") {
                clause.constraints = include;
            } else if self.eat("indexes") {
                clause.indexes = include;
            } else if self.eat("comments") {
                clause.comments = include;
            } else if self.eat("identity") {
                clause.identity = include;
            } else if self.eat("generated") {
                clause.generated = include;
            } else if self.eat("statistics") {
                clause.statistics = include;
            } else if self.eat("storage") {
                clause.storage = include;
            } else if self.eat("compression") {
                clause.compression = include;
            } else if self.eat("all") {
                clause.statistics = include;
                clause.storage = include;
                clause.compression = include;
                clause.identity = include;
                clause.generated = include;
                clause.defaults = include;
                clause.constraints = include;
                clause.indexes = include;
                clause.comments = include;
            } else {
                return Err(SqlError::new("0A000", "unsupported LIKE option"));
            }
        }
        Ok(clause)
    }

    pub(super) fn create_check(&mut self, name: Option<String>) -> Result<CheckDefinition> {
        let sql = self.check_definition()?;
        let unenforced = if self.is("not")
            && self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|t| matches!(&t.kind,TokenKind::Word(w) if w=="enforced"))
        {
            self.cursor += 2;
            true
        } else {
            self.eat("enforced");
            false
        };
        let no_inherit = self.eat("no");
        if no_inherit {
            self.expect("inherit")?;
        }
        Ok(CheckDefinition {
            no_inherit,
            name,
            sql,
            unenforced,
        })
    }
    pub(super) fn check_definition(&mut self) -> Result<String> {
        self.expect("(")?;
        let start = self
            .tokens
            .get(self.cursor)
            .ok_or_else(|| self.fail("expected check expression"))?
            .position
            - 1;
        self.allow_row_cast = true;
        self.expr(0)?;
        self.allow_row_cast = false;
        let end = self
            .tokens
            .get(self.cursor)
            .ok_or_else(|| self.fail("expected closing check parenthesis"))?
            .position
            - 1;
        self.expect(")")?;
        Ok(self.source[start..end].iter().collect())
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Generation {
    Always,
    ByDefault,
    Stored(String),
    Virtual(String),
}

impl Generation {
    pub fn identity(&self) -> bool {
        matches!(self, Self::Always | Self::ByDefault)
    }
}

impl Parser<'_> {
    pub(super) fn generation(&mut self) -> Result<Generation> {
        let always = self.eat("always");
        if !always {
            self.expect("by")?;
            self.expect("default")?;
        }
        self.expect("as")?;
        if self.eat("identity") {
            return Ok(if always {
                Generation::Always
            } else {
                Generation::ByDefault
            });
        }
        if !always {
            return Err(SqlError::new(
                "42601",
                "for a generated column, GENERATED ALWAYS must be specified",
            ));
        }
        let expression = self.check_definition()?;
        if self.eat("stored") {
            Ok(Generation::Stored(expression))
        } else {
            self.eat("virtual");
            Ok(Generation::Virtual(expression))
        }
    }
}
