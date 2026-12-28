use super::*;
use crate::sql::engine::rules::{Action, Event, Rule};
impl Parser<'_> {
    pub(super) fn write_rule(&mut self) -> Result<Statement> {
        let name = self.identifier()?;
        self.expect("as")?;
        self.expect("on")?;
        let event = if self.eat("insert") {
            Event::Insert
        } else if self.eat("update") {
            Event::Update
        } else {
            self.expect("delete")?;
            Event::Delete
        };
        self.expect("to")?;
        let relation = self.relation_name()?;
        let condition = if self.eat("where") {
            self.expect(if event == Event::Delete { "old" } else { "new" })?;
            self.expect(".")?;
            let field = self.identifier()?;
            self.expect("<>")?;
            Some((field, self.string_literal()?))
        } else {
            None
        };
        self.expect("do")?;
        let instead = self.eat("instead");
        if !instead {
            self.eat("also");
        }
        let mut actions = Vec::new();
        if !self.eat("nothing") {
            let list = self.eat("(");
            loop {
                if actions.len() >= 32 {
                    return Err(SqlError::new("54000", "too many rule actions"));
                }
                if self.eat("notify") {
                    actions.push(Action::Notify(self.identifier()?));
                } else {
                    let insert = self.eat("insert");
                    if insert {
                        self.expect("into")?;
                    } else {
                        self.expect("delete")?;
                        self.expect("from")?;
                    }
                    if self.relation_name()? != relation {
                        return Err(SqlError::new(
                            "0A000",
                            "only same-table rule actions are supported",
                        ));
                    }
                    if insert {
                        self.expect("default")?;
                        self.expect("values")?;
                        actions.push(Action::InsertDefault);
                    } else {
                        actions.push(Action::DeleteAll);
                    }
                }
                if !list || self.eat(")") {
                    break;
                }
                self.expect(";")?;
                if self.eat(")") {
                    break;
                }
            }
        }
        Ok(Statement::WriteRule(
            name.clone(),
            relation,
            Some(Box::new(Rule {
                name,
                event,
                instead,
                condition,
                actions,
            })),
        ))
    }
}
