use super::parser::Statement;
use super::{Catalog, Output, SqlError, engine, parser};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, OwnedMutexGuard};

struct Transaction {
    committed: OwnedMutexGuard<Catalog>,
    working: Catalog,
    failed: bool,
}

pub struct Session {
    catalog: Arc<Mutex<Catalog>>,
    transaction: Option<Transaction>,
}

impl Session {
    pub fn new(catalog: Arc<Mutex<Catalog>>) -> Self {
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

    async fn lock(&self) -> Result<OwnedMutexGuard<Catalog>, SqlError> {
        tokio::time::timeout(Duration::from_secs(30), self.catalog.clone().lock_owned())
            .await
            .map_err(|_| SqlError::new("55P03", "database lock timeout"))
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
            let tag = if commit { "COMMIT" } else { "ROLLBACK" };
            return match self.transaction.take() {
                Some(mut tx) => {
                    if commit && !tx.failed {
                        *tx.committed = tx.working;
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
            let working = committed.clone();
            self.transaction = Some(Transaction {
                committed,
                working,
                failed: false,
            });
            return Ok((Output::command("BEGIN"), None));
        }
        let output = match &mut self.transaction {
            Some(tx) => engine::execute(statement, &mut tx.working)?,
            None => {
                let mut catalog = self.lock().await?;
                engine::execute(statement, &mut catalog)?
            }
        };
        Ok((output, None))
    }
}
