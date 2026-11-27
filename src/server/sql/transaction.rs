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
    failed: bool,
    dirty: bool,
}

pub struct Session {
    catalog: Arc<Mutex<Database>>,
    transaction: Option<Transaction>,
}

impl Session {
    pub fn new(catalog: Arc<Mutex<Database>>) -> Self {
        Self {
            catalog,
            transaction: None,
        }
    }

    pub fn status(&self) -> u8 {
        match &self.transaction {
            None => b'I',
            Some(tx) if tx.failed => b'E',
            Some(_) => b'T',
        }
    }

    pub fn fail(&mut self) {
        if let Some(tx) = &mut self.transaction {
            tx.failed = true;
        }
    }

    async fn lock(&self) -> Result<OwnedMutexGuard<Database>, SqlError> {
        let guard =
            tokio::time::timeout(Duration::from_secs(30), self.catalog.clone().lock_owned())
                .await
                .map_err(|_| SqlError::new("55P03", "database lock timeout"))?;
        guard.available()?;
        Ok(guard)
    }

    pub async fn query(&mut self, sql: &str) -> Result<(Output, Option<SqlError>), SqlError> {
        let result = self.execute(sql).await;
        if result.is_err() {
            self.fail();
        }
        result
    }

    async fn execute(&mut self, sql: &str) -> Result<(Output, Option<SqlError>), SqlError> {
        let statement = parser::parse(sql)?;
        if matches!(statement, Statement::Empty) {
            return Ok((Output::command(""), None));
        }
        if matches!(statement, Statement::Commit | Statement::Rollback) {
            let commit = matches!(statement, Statement::Commit);
            if commit && self.transaction.is_none() {
                // Do not turn a retry after uncertain storage failure into a successful COMMIT.
                let _guard = self.lock().await?;
            }
            let tag = if commit { "COMMIT" } else { "ROLLBACK" };
            return match self.transaction.take() {
                Some(mut tx) => {
                    if commit {
                        tx.committed.available()?;
                    }
                    if commit && !tx.failed && tx.dirty {
                        tx.committed.publish(tx.working)?;
                    }
                    Ok((
                        Output::command(if commit && tx.failed { "ROLLBACK" } else { tag }),
                        None,
                    ))
                }
                None => Ok((
                    Output::command(tag),
                    Some(SqlError::new(
                        "25P01",
                        "there is no transaction in progress",
                    )),
                )),
            };
        }
        if self.transaction.as_ref().is_some_and(|tx| tx.failed) {
            return Err(SqlError::new(
                "25P02",
                "current transaction is aborted, commands ignored until end of transaction block",
            ));
        }
        if matches!(statement, Statement::Begin) {
            if self.transaction.is_some() {
                return Ok((
                    Output::command("BEGIN"),
                    Some(SqlError::new(
                        "25001",
                        "there is already a transaction in progress",
                    )),
                ));
            }
            let committed = self.lock().await?;
            let working = committed.catalog.clone();
            self.transaction = Some(Transaction {
                committed,
                working,
                failed: false,
                dirty: false,
            });
            return Ok((Output::command("BEGIN"), None));
        }
        let write = matches!(
            statement,
            Statement::Create(..) | Statement::Insert(..) | Statement::Drop(..)
        );
        let output = match &mut self.transaction {
            Some(tx) => {
                tx.committed.available()?;
                let output = engine::execute(statement, &mut tx.working)?;
                tx.dirty |= write;
                output
            }
            None => {
                let mut catalog = self.lock().await?;
                if write {
                    let mut working = catalog.catalog.clone();
                    let output = engine::execute(statement, &mut working)?;
                    catalog.publish(working)?;
                    output
                } else {
                    engine::execute(statement, &mut catalog.catalog)?
                }
            }
        };
        Ok((output, None))
    }
}
