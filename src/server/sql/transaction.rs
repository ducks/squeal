use super::parser::Statement;
use super::{Catalog, Output, SqlError, engine, parser};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, OwnedMutexGuard};

pub struct Database {
    catalog: Catalog,
    store: Option<crate::storage::Store>,
    failed: Option<String>,
}

impl Database {
    pub fn memory() -> Self {
        Self {
            catalog: Catalog::default(),
            store: None,
            failed: None,
        }
    }
    pub fn durable(catalog: Catalog, store: crate::storage::Store) -> Self {
        Self {
            catalog,
            store: Some(store),
            failed: None,
        }
    }
    fn available(&self) -> Result<(), SqlError> {
        if self.store.as_ref().is_some_and(|store| !store.healthy()) {
            return Err(SqlError::new(
                "58030",
                "database unavailable after data-directory storage failure; restart required",
            ));
        }
        if let Some(reason) = &self.failed {
            return Err(SqlError::new(
                "58030",
                format!("database unavailable after storage failure; restart required: {reason}"),
            ));
        }
        Ok(())
    }
    fn publish(&mut self, working: Catalog) -> Result<(), SqlError> {
        self.available()?;
        if let Some(store) = &mut self.store {
            if let Err(error) = store.commit(&working) {
                let reason = format!("{error:#}");
                self.failed = Some(reason.clone());
                return Err(SqlError::new(
                    "58030",
                    format!(
                        "storage failure; commit outcome uncertain; restart required: {reason}"
                    ),
                ));
            }
        }
        self.catalog = working;
        crate::fault::point("after_publish");
        Ok(())
    }
}

struct Transaction {
    committed: OwnedMutexGuard<Database>,
    working: Catalog,
    dirty: bool,
    executed: bool,
}

enum Ownership {
    Idle,
    Implicit(Transaction),
    Explicit(Transaction),
    FailedExplicit,
}

pub struct SyncOutcome {
    pub status: u8,
    pub transaction_ended: bool,
}

pub struct Session {
    catalog: Arc<Mutex<Database>>,
    ownership: Ownership,
    transaction_ended: bool,
    snapshot_leases: Vec<std::sync::Weak<engine::SnapshotData>>,
    settings: super::settings_state::SettingsState,
}

impl Session {
    pub fn evaluation_context(&self) -> super::types::EvaluationContext {
        self.settings.evaluation_context()
    }
    pub async fn bind_snapshot(
        &mut self,
        statement: &super::PreparedStatement,
        budget: usize,
    ) -> Result<Option<super::SelectSnapshot>, SqlError> {
        if !matches!(statement.plan, super::prepared::Plan::Select { .. }) {
            return Ok(None);
        }
        let snapshot = self
            .prepare_extended(|catalog| statement.bind_snapshot(catalog, budget))
            .await?;
        self.snapshot_leases
            .retain(|lease| lease.strong_count() > 0);
        if let Some(snapshot) = &snapshot {
            self.snapshot_leases.push(snapshot.lease());
        }
        Ok(snapshot)
    }

    pub async fn revalidate_statement(
        &mut self,
        statement: &super::PreparedStatement,
    ) -> Result<(), SqlError> {
        self.prepare_extended(|catalog| statement.revalidate(catalog))
            .await
    }

    pub fn take_transaction_ended(&mut self) -> bool {
        std::mem::take(&mut self.transaction_ended)
    }

    pub async fn prepare_statement(
        &mut self,
        sql: &str,
        initial_types: &[super::Type],
    ) -> Result<super::PreparedStatement, SqlError> {
        let result = async {
            let statement = parser::parse(sql)?;
            if matches!(statement, Statement::Commit | Statement::Rollback)
                || (matches!(statement, Statement::Empty)
                    && matches!(self.ownership, Ownership::FailedExplicit))
            {
                return super::PreparedStatement::utility(statement, initial_types);
            }
            self.prepare_extended(|catalog| {
                super::PreparedStatement::prepare(statement, catalog, initial_types)
            })
            .await
        }
        .await;
        if result.is_err() {
            self.extended_error();
        }
        result
    }

    #[cfg(test)]
    pub async fn execute_prepared(
        &mut self,
        statement: &super::PreparedStatement,
        values: &[super::Value],
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        self.execute_bound(statement, values, None).await
    }

    pub async fn execute_bound(
        &mut self,
        statement: &super::PreparedStatement,
        values: &[super::Value],
        snapshot: Option<&super::SelectSnapshot>,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        let result = async {
            statement.validate_parameters(values)?;
            match &statement.plan {
                super::prepared::Plan::Utility(syntax) => {
                    if !matches!(syntax, Statement::Commit | Statement::Rollback) {
                        self.start_extended_command().await?;
                    }
                    self.execute_statement(syntax.clone()).await
                }
                super::prepared::Plan::Insert(plan) => self
                    .execute_prepared_insert(plan.clone(), values)
                    .await
                    .map(|output| (output, None)),
                super::prepared::Plan::Select { .. } => {
                    self.start_extended_command().await?;
                    match &mut self.ownership {
                        Ownership::Implicit(tx) | Ownership::Explicit(tx) => statement
                            .execute_select(
                                snapshot.map_or(&tx.working, |snapshot| snapshot.catalog()),
                                values,
                                self.settings.evaluation_context(),
                            )
                            .inspect(|_| tx.executed = true)
                            .map(|output| (output, None)),
                        _ => Err(SqlError::new(
                            "XX000",
                            "extended SELECT has no catalog ownership",
                        )),
                    }
                }
            }
        }
        .await;
        if result.is_err() {
            self.extended_error();
        }
        result
    }

    #[cfg(test)]
    pub fn new(catalog: Arc<Mutex<Database>>) -> Self {
        Self::with_settings(catalog, super::Settings::default())
    }

    pub fn with_settings(catalog: Arc<Mutex<Database>>, defaults: super::Settings) -> Self {
        Self {
            catalog,
            ownership: Ownership::Idle,
            transaction_ended: false,
            snapshot_leases: Vec::new(),
            settings: super::settings_state::SettingsState::new(defaults),
        }
    }

    pub fn parameter_status_changes(&mut self) -> Vec<(String, String)> {
        self.settings.changes()
    }

    pub fn status(&self) -> u8 {
        match self.ownership {
            Ownership::Idle => b'I',
            Ownership::FailedExplicit => b'E',
            Ownership::Implicit(_) | Ownership::Explicit(_) => b'T',
        }
    }

    pub fn fail(&mut self) {
        self.extended_error();
    }

    pub fn extended_error(&mut self) {
        self.settings.finish(false);
        let previous = std::mem::replace(&mut self.ownership, Ownership::Idle);
        self.ownership = match previous {
            Ownership::Explicit(_) | Ownership::FailedExplicit => Ownership::FailedExplicit,
            Ownership::Implicit(_) | Ownership::Idle => Ownership::Idle,
        };
        self.transaction_ended = true;
        self.snapshot_leases.clear();
    }

    async fn lock(&self) -> Result<OwnedMutexGuard<Database>, SqlError> {
        let guard =
            tokio::time::timeout(Duration::from_secs(30), self.catalog.clone().lock_owned())
                .await
                .map_err(|_| SqlError::new("55P03", "database lock timeout"))?;
        guard.available()?;
        Ok(guard)
    }

    fn aborted() -> SqlError {
        SqlError::new(
            "25P02",
            "current transaction is aborted, commands ignored until end of transaction block",
        )
    }

    pub async fn start_extended_command(&mut self) -> Result<(), SqlError> {
        match &self.ownership {
            Ownership::FailedExplicit => Err(Self::aborted()),
            Ownership::Implicit(tx) | Ownership::Explicit(tx) => tx.committed.available(),
            Ownership::Idle => {
                let committed = self.lock().await?;
                let working = committed.catalog.clone();
                self.settings.begin();
                self.ownership = Ownership::Implicit(Transaction {
                    committed,
                    working,
                    dirty: false,
                    executed: false,
                });
                Ok(())
            }
        }
    }

    // Failed blocks allow separately prepared transaction-exit utilities, not
    // catalog-backed preparation. Plans must not borrow the working catalog.
    pub async fn prepare_extended<T, F>(&mut self, prepare: F) -> Result<T, SqlError>
    where
        F: FnOnce(&Catalog) -> Result<T, SqlError>,
    {
        let result = match self.start_extended_command().await {
            Ok(()) => match &self.ownership {
                Ownership::Implicit(tx) | Ownership::Explicit(tx) => prepare(&tx.working),
                _ => unreachable!("successful extended start owns a catalog"),
            },
            Err(error) => Err(error),
        };
        if result.is_err() {
            self.extended_error();
        }
        result
    }

    pub async fn execute_prepared_insert(
        &mut self,
        plan: engine::PreparedInsert,
        values: &[super::types::Value],
    ) -> Result<Output, SqlError> {
        let result = match self.start_extended_command().await {
            Ok(()) => match &mut self.ownership {
                Ownership::Implicit(tx) | Ownership::Explicit(tx) => plan
                    .execute_with_context(
                        &mut tx.working,
                        values,
                        self.settings.evaluation_context(),
                    )
                    .inspect(|_| {
                        tx.dirty = true;
                        tx.executed = true;
                    }),
                _ => unreachable!("successful extended start owns a catalog"),
            },
            Err(error) => Err(error),
        };
        if result.is_err() {
            self.extended_error();
        }
        result
    }

    pub async fn sync(&mut self) -> Result<SyncOutcome, SqlError> {
        if matches!(self.ownership, Ownership::Implicit(_)) {
            let Ownership::Implicit(mut tx) =
                std::mem::replace(&mut self.ownership, Ownership::Idle)
            else {
                unreachable!()
            };
            self.transaction_ended = true;
            self.snapshot_leases.clear();
            let result = tx.committed.available().and_then(|()| {
                if tx.dirty {
                    tx.committed.publish(tx.working)
                } else {
                    Ok(())
                }
            });
            self.settings.finish(result.is_ok());
            result?;
        }
        Ok(SyncOutcome {
            status: self.status(),
            transaction_ended: std::mem::take(&mut self.transaction_ended),
        })
    }

    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "Extended execution precedes wire integration")
    )]
    pub async fn extended_query(
        &mut self,
        sql: &str,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        let result = async {
            let statement = parser::parse(sql)?;
            // Failed blocks still permit transaction-exit commands.
            if !matches!(statement, Statement::Commit | Statement::Rollback) {
                self.start_extended_command().await?;
            }
            self.execute_statement(statement).await
        }
        .await;
        if result.is_err() {
            self.extended_error();
        }
        result
    }

    pub async fn query(&mut self, sql: &str) -> Result<(Output, Option<SqlError>), SqlError> {
        let result = if matches!(self.ownership, Ownership::Implicit(_)) {
            Err(SqlError::new(
                "0A000",
                "simple Query during an unsynchronized extended cycle is not supported",
            ))
        } else {
            match parser::parse(sql) {
                Ok(statement) => self.execute_statement(statement).await,
                Err(error) => Err(error),
            }
        };
        if result.is_err() {
            self.fail();
        }
        result
    }

    pub async fn start_copy(
        &mut self,
        sql: &str,
    ) -> Result<Option<super::copy_input::CopyInput>, SqlError> {
        let Ok(Statement::CopyFrom(name, columns)) = parser::parse(sql) else {
            return Ok(None);
        };
        if matches!(self.ownership, Ownership::Implicit(_)) {
            self.fail();
            return Err(SqlError::new(
                "0A000",
                "simple Query during an unsynchronized extended cycle is not supported",
            ));
        }
        let context = self.settings.evaluation_context();
        self.prepare_extended(|catalog| {
            let plan = engine::prepare_insert(name, columns, vec![], catalog, &[])?;
            plan.validate_copy_defaults(context)?;
            Ok(plan)
        })
        .await
        .map(|plan| Some(super::copy_input::CopyInput::new(plan)))
    }

    pub async fn finish_copy(
        &mut self,
        input: super::copy_input::CopyInput,
    ) -> Result<Output, SqlError> {
        let result = async {
            let (plan, rows) = input.finish()?;
            let count = rows.len();
            let plan = self
                .prepare_extended(|catalog| plan.with_copy_rows(rows, catalog))
                .await?;
            self.execute_prepared_insert(plan, &[]).await?;
            self.sync().await?;
            Ok(Output::command(format!("COPY {count}")))
        }
        .await;
        if result.is_err() {
            self.fail();
        }
        result
    }

    async fn execute_statement(
        &mut self,
        statement: Statement,
    ) -> Result<(Output, Option<SqlError>), SqlError> {
        if matches!(statement, Statement::Empty) {
            return Ok((Output::command(""), None));
        }
        if matches!(statement, Statement::Commit | Statement::Rollback) {
            let commit = matches!(statement, Statement::Commit);
            if commit && matches!(self.ownership, Ownership::Idle | Ownership::FailedExplicit) {
                // A retry cannot turn an uncertain durable commit into success.
                let _guard = self.lock().await?;
            }
            let tag = if commit { "COMMIT" } else { "ROLLBACK" };
            // Parse/Bind may own a working catalog without having entered an
            // implicit execution block. Such an exit still warns like idle.
            let prepare_only = matches!(&self.ownership, Ownership::Implicit(tx) if !tx.executed);
            let previous = std::mem::replace(&mut self.ownership, Ownership::Idle);
            self.transaction_ended = true;
            self.snapshot_leases.clear();
            return match previous {
                Ownership::Implicit(mut tx) | Ownership::Explicit(mut tx) => {
                    let result = if commit {
                        tx.committed.available().and_then(|()| {
                            if tx.dirty {
                                tx.committed.publish(tx.working)
                            } else {
                                Ok(())
                            }
                        })
                    } else {
                        Ok(())
                    };
                    self.settings.finish(commit && result.is_ok());
                    result?;
                    Ok((
                        Output::command(tag),
                        if prepare_only {
                            self.settings.warning(SqlError::new(
                                "25P01",
                                "there is no transaction in progress",
                            ))
                        } else {
                            None
                        },
                    ))
                }
                Ownership::FailedExplicit => Ok((Output::command("ROLLBACK"), None)),
                Ownership::Idle => Ok((
                    Output::command(tag),
                    self.settings.warning(SqlError::new(
                        "25P01",
                        "there is no transaction in progress",
                    )),
                )),
            };
        }
        if matches!(self.ownership, Ownership::FailedExplicit) {
            return Err(Self::aborted());
        }
        if matches!(statement, Statement::Begin) {
            if matches!(self.ownership, Ownership::Explicit(_)) {
                return Ok((
                    Output::command("BEGIN"),
                    self.settings.warning(SqlError::new(
                        "25001",
                        "there is already a transaction in progress",
                    )),
                ));
            }
            if matches!(self.ownership, Ownership::Idle) {
                self.start_extended_command().await?;
            }
            let Ownership::Implicit(tx) = std::mem::replace(&mut self.ownership, Ownership::Idle)
            else {
                unreachable!()
            };
            self.ownership = Ownership::Explicit(tx);
            return Ok((Output::command("BEGIN"), None));
        }
        if let Statement::Drop(name) = &statement {
            self.snapshot_leases
                .retain(|lease| lease.strong_count() > 0);
            if self
                .snapshot_leases
                .iter()
                .filter_map(std::sync::Weak::upgrade)
                .any(|lease| name.public_visible() && lease.references_table(&name.name))
            {
                return Err(SqlError::new(
                    "55006",
                    format!(
                        "cannot DROP TABLE \"{name}\" because it is being used by active queries in this session"
                    ),
                ));
            }
        }
        if let Statement::Setting(command) = statement {
            match &self.ownership {
                Ownership::Implicit(tx) | Ownership::Explicit(tx) => tx.committed.available()?,
                Ownership::Idle => {
                    let _guard = self.lock().await?;
                }
                Ownership::FailedExplicit => return Err(Self::aborted()),
            }
            let in_block = matches!(self.ownership, Ownership::Explicit(_))
                || matches!(&self.ownership, Ownership::Implicit(tx) if tx.executed);
            let result = self.settings.execute(command, in_block)?;
            if let Ownership::Implicit(tx) | Ownership::Explicit(tx) = &mut self.ownership {
                tx.executed = true;
            }
            return Ok(result);
        }
        let write = matches!(
            statement,
            Statement::Create(..)
                | Statement::Insert(..)
                | Statement::Drop(..)
                | Statement::CreateSequence(..)
                | Statement::DropSequence(..)
        );
        let output = match &mut self.ownership {
            Ownership::Implicit(tx) | Ownership::Explicit(tx) => {
                tx.committed.available()?;
                let output = engine::execute_with_context(
                    statement,
                    &mut tx.working,
                    self.settings.evaluation_context(),
                )?;
                tx.dirty |= write;
                tx.executed = true;
                output
            }
            Ownership::Idle => {
                let mut catalog = self.lock().await?;
                if write {
                    let mut working = catalog.catalog.clone();
                    let output = engine::execute_with_context(
                        statement,
                        &mut working,
                        self.settings.evaluation_context(),
                    )?;
                    catalog.publish(working)?;
                    output
                } else {
                    engine::execute_with_context(
                        statement,
                        &mut catalog.catalog,
                        self.settings.evaluation_context(),
                    )?
                }
            }
            Ownership::FailedExplicit => return Err(Self::aborted()),
        };
        Ok((output, None))
    }
}
