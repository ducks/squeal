use super::*;
use crate::sql::engine::rules::{Action, Event, Input, InsertAction, Rule};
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
                    let target = self.relation_name()?;
                    if insert
                        && target.name != relation.name
                        && event == Event::Insert
                        && !instead
                        && condition.is_none()
                        && !list
                    {
                        actions.push(Action::Insert(Box::new(self.insert_rule_action(target)?)));
                    } else if target != relation {
                        return Err(SqlError::new(
                            "0A000",
                            "unsupported cross-table rule action",
                        ));
                    } else if insert
                        && event == Event::Insert
                        && instead
                        && condition.is_none()
                        && !list
                        && self.eat("values")
                    {
                        self.expect("(")?;
                        let mut expressions = Vec::new();
                        loop {
                            let start = self
                                .tokens
                                .get(self.cursor)
                                .ok_or_else(|| self.syntax())?
                                .position
                                - 1;
                            self.expr(0)?;
                            let end = self
                                .tokens
                                .get(self.cursor)
                                .ok_or_else(|| self.syntax())?
                                .position
                                - 1;
                            expressions.push(self.source[start..end].iter().collect());
                            if !self.eat(",") {
                                break;
                            }
                        }
                        self.expect(")")?;
                        actions.push(Action::SelfInsert(expressions));
                    } else if insert {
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

    fn insert_rule_action(&mut self, target: RelationName) -> Result<InsertAction> {
        self.expect("(")?;
        let columns = self.insert_columns()?;
        let select = self.eat("select");
        if !select {
            self.expect("values")?;
        }
        let mut rows = Vec::new();
        loop {
            if !select {
                self.expect("(")?;
            }
            let mut row = Vec::new();
            loop {
                let input = if self.eat("new") {
                    self.expect(".")?;
                    Input::New(self.identifier()?)
                } else {
                    match self.expr(0)?.kind {
                        ExprKind::Literal(Value::Integer(n), Type::Int4) => {
                            Input::Integer(n as i32)
                        }
                        ExprKind::Literal(Value::Text(s), Type::Unknown) => Input::Text(s),
                        _ => {
                            return Err(SqlError::new(
                                "0A000",
                                "unsupported INSERT rule expression",
                            ));
                        }
                    }
                };
                row.push(input);
                if !self.eat(",") {
                    break;
                }
            }
            rows.push(row);
            if select {
                break;
            }
            self.expect(")")?;
            if !self.eat(",") {
                break;
            }
        }
        Ok(InsertAction {
            target,
            columns,
            select,
            rows,
            slot: 0,
        })
    }
}
