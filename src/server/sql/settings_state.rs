use super::settings::{Settings, SettingsCommand};
use super::{Column, Output, SqlError, Type, Value};

struct Frame {
    before: Settings,
    commit: Settings,
}

pub(super) struct SettingsState {
    current: Settings,
    defaults: Settings,
    reported: Settings,
    frame: Option<Frame>,
}

impl SettingsState {
    pub fn idle_transaction_timeout_millis(&self) -> u32 {
        self.current.idle_transaction_timeout_millis()
    }
    pub fn lock_timeout_millis(&self) -> u32 {
        self.current.lock_timeout_millis()
    }
    pub fn evaluation_context(&self) -> super::types::EvaluationContext<'static> {
        self.current.evaluation_context()
    }
    pub fn new(defaults: Settings) -> Self {
        Self {
            current: defaults.clone(),
            reported: defaults.clone(),
            defaults,
            frame: None,
        }
    }

    pub fn begin(&mut self) {
        self.frame = Some(Frame {
            before: self.current.clone(),
            commit: self.current.clone(),
        });
    }

    pub fn finish(&mut self, commit: bool) {
        if let Some(frame) = self.frame.take() {
            self.current = if commit { frame.commit } else { frame.before };
        }
    }

    pub fn warning(&self, warning: SqlError) -> Option<SqlError> {
        self.current.allows_notice("WARNING").then_some(warning)
    }

    pub fn changes(&mut self) -> Vec<(String, String)> {
        let previous = self.reported.parameter_status();
        let changes = self
            .current
            .parameter_status()
            .into_iter()
            .filter(|(name, value)| !previous.contains(&(*name, *value)))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        self.reported = self.current.clone();
        changes
    }

    pub fn execute(
        &mut self,
        command: SettingsCommand,
        in_block: bool,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        match command {
            SettingsCommand::Show { name } => {
                let (name, value) = self.current.get(&name)?;
                Ok((
                    Output {
                        relations: Default::default(),
                        columns: vec![Column {
                            qualifier: None,
                            name: name.into(),
                            ty: Type::Text,
                        }],
                        rows: vec![vec![Value::Text(value)]],
                        tag: "SHOW".into(),
                    },
                    None,
                ))
            }
            SettingsCommand::Set { local, name, value } => {
                let value = match value {
                    Some(value) => value,
                    None => self.defaults.get(&name)?.1,
                };
                let mut next = self.current.clone();
                next.assign(&name, &value)?;
                let notice = if local && !in_block {
                    self.warning(SqlError::new(
                        "25P01",
                        "SET LOCAL can only be used in transaction blocks",
                    ))
                } else {
                    None
                };
                if !local {
                    if let Some(frame) = &mut self.frame {
                        frame.commit.assign(&name, &next.get(&name)?.1)?;
                    }
                }
                // Idle simple Query finishes its command transaction immediately.
                // Extended preparation owns a frame even before the first Execute.
                if !local || self.frame.is_some() {
                    self.current = next;
                }
                Ok((Output::command("SET"), notice))
            }
            SettingsCommand::Reset { name } => {
                let mut next = self.current.clone();
                next.reset(name.as_deref(), &self.defaults)?;
                if let Some(frame) = &mut self.frame {
                    frame.commit.reset(name.as_deref(), &self.defaults)?;
                }
                self.current = next;
                Ok((Output::command("RESET"), None))
            }
        }
    }
}
