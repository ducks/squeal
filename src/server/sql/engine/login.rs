use super::*;
use crate::sql::parser::login::{self, Command, Step};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Events {
    flag: bool,
    pub(super) owner: String,
    entries: BTreeMap<String, Event>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    oid: u32,
    function: u32,
    enabled: u8,
}

impl Events {
    pub(super) fn empty(&self) -> bool {
        !self.flag && self.entries.is_empty()
    }
    pub(super) fn bytes(&self) -> usize {
        self.entries.len() * 192 + self.owner.len()
    }
    pub(super) fn references(&self, oid: u32) -> bool {
        self.entries.values().any(|e| e.function == oid)
    }
    pub(super) fn table(&self) -> Table {
        column_catalogs::relation(
            "pg_event_trigger",
            &[
                ("oid", Type::Oid),
                ("evtname", Type::Name),
                ("evtevent", Type::Name),
                ("evtowner", Type::Oid),
                ("evtfoid", Type::Oid),
                ("evtenabled", Type::Char),
                ("evttags", Type::Array(crate::sql::array::Element::Text)),
            ],
            self.entries
                .iter()
                .map(|(name, e)| {
                    vec![
                        Value::Integer(e.oid.into()),
                        Value::Text(name.clone()),
                        Value::Text("login".into()),
                        Value::Integer(10),
                        Value::Integer(e.function.into()),
                        Value::Byte(e.enabled),
                        Value::Null,
                    ]
                })
                .collect(),
        )
    }
}

impl Catalog {
    pub(in crate::sql) fn login_flag(&self) -> bool {
        self.events.flag
    }

    pub(super) fn validate_events(&self) -> Result<()> {
        let mut ids = BTreeSet::new();
        if self.events.entries.len() > 32
            || (!self.events.empty()
                && (self.events.owner.is_empty()
                    || self.events.owner.len() > 63
                    || self.events.owner.contains('\0')))
            || self.events.entries.iter().any(|(name, e)| {
                name.is_empty()
                    || name.len() > 63
                    || name.contains('\0')
                    || !ids.insert(e.oid)
                    || !(relation_identity::FIRST_USER_OID..self.next_relation_oid.unwrap_or(0))
                        .contains(&u64::from(e.oid))
                    || !matches!(e.enabled, b'D' | b'A' | b'O')
                    || (e.enabled != b'D' && !self.events.flag)
                    || self
                        .routines
                        .definitions
                        .get(&e.function)
                        .is_none_or(|d| !d.event)
            })
        {
            return Err(limit("invalid login event trigger metadata"));
        }
        Ok(())
    }

    pub(super) fn login_event(
        &mut self,
        cmd: Command,
        user: &str,
        path: crate::sql::SearchPath,
    ) -> Result<Output> {
        if user != self.namespaces.acls.owner()
            || (!self.events.empty() && user != self.events.owner)
        {
            return Err(SqlError::new(
                "42501",
                "permission denied to manage event triggers",
            ));
        }
        let mut next = self.clone();
        let missing =
            |n: &str| SqlError::new("42704", format!("event trigger \"{n}\" does not exist"));
        let tag = match cmd {
            Command::Create(name, function) => {
                let schema = self.function_schema(&function, path)?;
                let oid = self
                    .routines
                    .resolve_signature(&schema, &function.name, &[])
                    .ok_or_else(|| {
                        SqlError::new("42883", format!("function {function}() does not exist"))
                    })?;
                if !self.routines.definitions[&oid].event {
                    return Err(SqlError::new(
                        "42P17",
                        format!("function {function} must return type event_trigger"),
                    ));
                }
                if self.events.entries.contains_key(&name) {
                    return Err(SqlError::new(
                        "42710",
                        format!("event trigger \"{name}\" already exists"),
                    ));
                }
                let id = next.reserve_relation_oid()?;
                next.events.entries.insert(
                    name,
                    Event {
                        oid: id,
                        function: oid,
                        enabled: b'O',
                    },
                );
                next.events.flag = true;
                next.events.owner = user.to_owned();
                "CREATE EVENT TRIGGER"
            }
            Command::Set(name, enabled) => {
                next.events
                    .entries
                    .get_mut(&name)
                    .ok_or_else(|| missing(&name))?
                    .enabled = enabled;
                if enabled != b'D' {
                    next.events.flag = true;
                }
                "ALTER EVENT TRIGGER"
            }
            Command::Drop(name) => {
                next.events
                    .entries
                    .remove(&name)
                    .ok_or_else(|| missing(&name))?;
                "DROP EVENT TRIGGER"
            }
        };
        next.column_catalogs = Default::default();
        next.validate()?;
        *self = next;
        Ok(Output::command(tag))
    }

    pub(in crate::sql) fn login_actions(&mut self, user: &str, skip: bool) -> Result<Vec<Step>> {
        if skip {
            if self.namespaces.acls.owner() != user {
                return Err(SqlError::new(
                    "42501",
                    "permission denied to set parameter \"event_triggers\"",
                ));
            }
            return Ok(Vec::new());
        }
        let mut result = Vec::new();
        let mut active = false;
        for e in self
            .events
            .entries
            .values()
            .filter(|event| event.enabled != b'D')
        {
            active = true;
            for step in login::compile(&self.routines.definitions[&e.function].body)? {
                if let Step::Insert(name, ..) = &step {
                    name.require_public_write()?;
                    if self.events.owner != user {
                        return Err(SqlError::new(
                            "42501",
                            format!("permission denied for table {}", name.name),
                        ));
                    }
                }
                result.push(step);
            }
        }
        // PostgreSQL clears its catalog hint lazily on the next login.
        if !active {
            self.events.flag = false;
            self.column_catalogs = Default::default();
        }
        Ok(result)
    }
}
