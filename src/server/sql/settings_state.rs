use super::settings::{Settings, SettingsCommand};
use super::{Column, Output, SqlError, Type, Value};

#[derive(Clone)]
struct Frame {
    before: Settings,
    commit: Settings,
}

#[derive(Clone)]
pub(super) struct SettingsState {
    local_buffers: Option<u32>,
    current: Settings,
    defaults: Settings,
    reported: Settings,
    frame: Option<Frame>,
}

impl SettingsState {
    pub(super) fn initialize_local_buffers(&mut self) {
        self.local_buffers
            .get_or_insert(self.current.scans.temp_buffers);
    }

    fn check_buffers(&self, next: &Settings) -> Result<(), SqlError> {
        let blocks = next.scans.temp_buffers;
        if self.local_buffers.is_some_and(|n| n != blocks) {
            return Err(SqlError::new("22023",format!("invalid value for parameter \"temp_buffers\": {blocks}")).detail("\"temp_buffers\" cannot be changed after any temporary tables have been accessed in the session."));
        }
        Ok(())
    }

    pub fn composite_type_mismatch(&self) -> &'static str {
        self.current.composite_type_mismatch
    }
    pub fn plan_cache_mode(&self) -> &'static str {
        self.current.plan_cache_mode
    }
    pub fn legacy_strings(&self) -> bool {
        self.current.standard_conforming_strings == "off"
    }
    pub fn warn_escapes(&self) -> bool {
        self.current.escape_string_warning && self.current.allows_notice("WARNING")
    }

    pub(super) fn search_path(&self) -> &str {
        &self.current.search_path
    }
    pub fn planner_rows(&self) -> Result<Vec<Vec<Value>>, SqlError> {
        self.current.planner_rows(&self.defaults)
    }
    pub fn active_role(&self) -> Option<u32> {
        self.current
            .role
            .as_ref()
            .or(self.current.authorization.as_ref())
            .map(|(_, oid)| *oid)
    }
    pub fn authorized(&self) -> Option<u32> {
        self.current.authorization.as_ref().map(|x| x.1)
    }
    pub fn authorize(&mut self, role: Option<(String, u32)>) {
        self.set_role(None);
        if let Some(frame) = &mut self.frame {
            frame.commit.authorization = role.clone()
        }
        self.current.authorization = role
    }
    pub fn set_role(&mut self, role: Option<(String, u32)>) {
        if let Some(frame) = &mut self.frame {
            frame.commit.role = role.clone();
        }
        self.current.role = role;
    }

    pub fn client_encoding(&self) -> &'static str {
        self.current.client_encoding()
    }

    pub fn idle_transaction_timeout_millis(&self) -> u32 {
        self.current.idle_transaction_timeout_millis()
    }
    pub fn statement_timeout_millis(&self) -> u32 {
        self.current.statement_timeout_millis()
    }
    pub fn lock_timeout_millis(&self) -> u32 {
        self.current.lock_timeout_millis()
    }
    pub fn evaluation_context(&self) -> super::types::EvaluationContext<'static> {
        self.current.evaluation_context()
    }
    pub fn new(defaults: Settings) -> Self {
        Self {
            local_buffers: None,
            current: defaults.clone(),
            reported: defaults.clone(),
            defaults,
            frame: None,
        }
    }

    pub fn restore(&mut self, saved: &Self) {
        self.current.clone_from(&saved.current);
        self.frame.clone_from(&saved.frame);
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

    pub fn allows_notice(&self) -> bool {
        self.current.allows_notice("NOTICE")
    }
    pub(super) fn stats_diagnostic(&self, mut diagnostic: SqlError) -> Option<SqlError> {
        if diagnostic.code == "00000" {
            return self.allows_notice().then_some(diagnostic);
        }
        diagnostic.warning = true;
        self.warning(diagnostic)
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

    pub fn set_config(
        &mut self,
        call: &super::session_call::Call,
        values: &[Value],
    ) -> Result<Output, SqlError> {
        let (name, value, local) = call.arguments(values)?;
        // A function call has a command transaction, even outside BEGIN.
        self.execute(
            SettingsCommand::Set {
                name: name.clone(),
                value,
                local,
            },
            true,
        )?;
        Ok(Output {
            is_query: true,
            relations: Default::default(),
            columns: call.columns(),
            rows: vec![vec![Value::Text(self.current.get(&name)?.1)]],
            tag: "SELECT 1".into(),
        })
    }

    pub(super) fn default_method(&self) -> &str {
        &self.current.default_method
    }
    pub fn execute(
        &mut self,
        command: SettingsCommand,
        in_block: bool,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        self.execute_checked(command, in_block, false)
    }
    pub(super) fn execute_checked(
        &mut self,
        command: SettingsCommand,
        in_block: bool,
        validated_method: bool,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        match command {
            SettingsCommand::Show { name } => {
                let (name, value) = if name == "role" {
                    (
                        "role",
                        self.current
                            .role
                            .as_ref()
                            .map_or_else(|| "none".to_owned(), |(name, _)| name.clone()),
                    )
                } else {
                    self.current.get(&name)?
                };
                Ok((
                    Output {
                        is_query: true,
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
                let method = validated_method && name == "default_table_access_method";
                if method {
                    next.default_method = value;
                } else {
                    next.assign(&name, &value)?;
                }
                if name.eq_ignore_ascii_case("temp_buffers") {
                    self.check_buffers(&next)?;
                }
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
                        if method {
                            frame.commit.default_method.clone_from(&next.default_method);
                        } else {
                            frame.commit.assign(&name, &next.get(&name)?.1)?;
                        }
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
                if name.as_deref() == Some("temp_buffers") {
                    self.check_buffers(&next)?;
                }
                if let Some(frame) = &mut self.frame {
                    frame.commit.reset(name.as_deref(), &self.defaults)?;
                }
                self.current = next;
                Ok((Output::command("RESET"), None))
            }
        }
    }
}
