use super::*;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub enum Event {
    Insert,
    Update,
    Delete,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Action {
    DeleteAll,
    InsertDefault,
    Notify(String),
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub name: String,
    pub event: Event,
    pub instead: bool,
    pub condition: Option<(String, String)>,
    pub actions: Vec<Action>,
}

impl Rule {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.name.len()
            + self
                .condition
                .as_ref()
                .map_or(0, |(a, b)| a.len() + b.len())
            + self
                .actions
                .iter()
                .map(|a| {
                    std::mem::size_of::<Action>()
                        + if let Action::Notify(name) = a {
                            name.len()
                        } else {
                            0
                        }
                })
                .sum::<usize>()
    }

    fn returning_error(&self, name: &str) -> SqlError {
        let op = match self.event {
            Event::Insert => "INSERT",
            Event::Update => "UPDATE",
            Event::Delete => "DELETE",
        };
        SqlError::new(
            "0A000",
            format!("cannot perform {op} RETURNING on relation \"{name}\""),
        )
        .hint(format!(
            "You need an unconditional ON {op} DO INSTEAD rule with a RETURNING clause."
        ))
    }
    fn copy_error(&self) -> SqlError {
        let reason = if !self.instead {
            "DO ALSO"
        } else if self.condition.is_some() {
            "conditional DO INSTEAD"
        } else if self.actions.is_empty() {
            "DO INSTEAD NOTHING"
        } else if self.actions.len() > 1 {
            "multi-statement DO INSTEAD"
        } else if matches!(self.actions[0], Action::Notify(_)) {
            return SqlError::new("0A000", "COPY query must not be a utility command");
        } else {
            return SqlError::new("0A000", "COPY query must have a RETURNING clause");
        };
        SqlError::new(
            "0A000",
            format!("{reason} rules are not supported for COPY"),
        )
    }
}

pub(super) fn validate(table: &Table) -> Result<()> {
    if table.rules.len() > 3 {
        return Err(limit("too many write rules"));
    }
    for (i, rule) in table.rules.iter().enumerate() {
        if rule.name.is_empty()
            || rule.name.contains('\0')
            || rule.actions.len() > 32
            || table.rules[..i]
                .iter()
                .any(|r| r.event == rule.event || r.name == rule.name)
            || rule
                .actions
                .iter()
                .any(|a| matches!(a,Action::Notify(name) if name.is_empty() || name.contains('\0')))
        {
            return Err(limit("invalid write rule"));
        }
        if let Some((name, _)) = &rule.condition {
            let col = table
                .columns
                .iter()
                .find(|c| c.name == *name)
                .ok_or_else(|| {
                    SqlError::new("42703", format!("column \"{name}\" does not exist"))
                })?;
            if col.ty != Type::Text {
                return Err(SqlError::new(
                    "0A000",
                    "write rule condition requires a text column",
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn change(
    catalog: &mut Catalog,
    relation: RelationName,
    name: String,
    rule: Option<Rule>,
    path: super::super::SearchPath,
) -> Result<Output> {
    require_writable_with_path(&relation, path, "relation")?;
    let mut candidate = catalog.clone();
    let table = candidate
        .tables
        .get_mut(&relation.name)
        .ok_or_else(|| SqlError::new("42P01", format!("relation \"{relation}\" does not exist")))?;
    let index = table.rules.iter().position(|r| r.name == name);
    let command = if let Some(rule) = rule {
        if index.is_some() {
            return Err(SqlError::new(
                "42710",
                format!("rule \"{name}\" for relation \"{relation}\" already exists"),
            ));
        }
        if table.rules.iter().any(|r| r.event == rule.event) {
            return Err(SqlError::new(
                "0A000",
                "only one rule per event is supported",
            ));
        }
        table.rules.push(rule);
        "CREATE RULE"
    } else {
        table.rules.remove(index.ok_or_else(|| {
            SqlError::new(
                "42704",
                format!("rule \"{name}\" for relation \"{relation}\" does not exist"),
            )
        })?);
        "DROP RULE"
    };
    candidate.validate()?;
    *catalog = candidate;
    Ok(Output::command(command))
}

impl Catalog {
    pub(in crate::sql) fn check_copy_rules(
        &self,
        statement: &Statement,
        returning: bool,
        path: super::super::SearchPath,
    ) -> Result<()> {
        let (name, event) = match statement {
            Statement::Insert(name, ..) | Statement::InsertSelect(name, ..) => {
                (name, Event::Insert)
            }
            Statement::Mutation(name, set, ..) => (
                name,
                if set.is_some() {
                    Event::Update
                } else {
                    Event::Delete
                },
            ),
            _ => return Ok(()),
        };
        let target = table_with_path(self, name, path)?;
        if let Some(rule) = target.rules.iter().find(|r| r.event == event) {
            if returning && rule.instead && rule.condition.is_none() {
                return Err(rule.returning_error(&name.name));
            }
            return Err(rule.copy_error());
        }
        Ok(())
    }
}

pub(super) fn suppress(table: &Table, name: &str, event: Event, returning: bool) -> Result<bool> {
    let Some(rule) = table.rules.iter().find(|r| r.event == event) else {
        return Ok(false);
    };
    if !rule.actions.is_empty() || rule.condition.is_some() || !rule.instead {
        return Err(SqlError::new(
            "0A000",
            "execution of rule actions is not supported",
        ));
    }
    if returning {
        return Err(rule.returning_error(name));
    }
    Ok(true)
}
