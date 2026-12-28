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
            } else if self.eat("all") {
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

    pub(super) fn check_definition(&mut self) -> Result<String> {
        self.expect("(")?;
        let start = self
            .tokens
            .get(self.cursor)
            .ok_or_else(|| self.fail("expected check expression"))?
            .position
            - 1;
        self.expr(0)?;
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
