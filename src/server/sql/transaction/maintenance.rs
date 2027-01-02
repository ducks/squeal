use super::*;
use crate::sql::{parser::ReindexScope, regclass};

fn system_relation(name: &crate::sql::relation::RelationName) -> bool {
    match name.schema.as_deref() {
        Some("pg_toast") => regclass::bootstrap::TOAST.iter().any(|(id, _)| {
            name.name == format!("pg_toast_{id}") || name.name == format!("pg_toast_{id}_index")
        }),
        None | Some("pg_catalog") => regclass::catalog_oid(&name.name).is_some(),
        _ => false,
    }
}

impl Session {
    pub(super) async fn maintenance(
        &mut self,
        mut statement: Statement,
        in_block: bool,
    ) -> Result<Output, SqlError> {
        let command = match statement {
            Statement::Vacuum(..) | Statement::Rewrite(_, None) => "VACUUM",
            Statement::ReindexScope(ReindexScope::Schema(_), _) => "REINDEX SCHEMA",
            Statement::ReindexScope(ReindexScope::System(_), _) => "REINDEX SYSTEM",
            Statement::ReindexScope(ReindexScope::Database(_), _) => "REINDEX DATABASE",
            Statement::ReindexTable(_, true, _) | Statement::ReindexIndex(_) => {
                "REINDEX CONCURRENTLY"
            }
            Statement::DropIndex(_, true) => "DROP INDEX CONCURRENTLY",
            Statement::CreateIndex(_, _, _, _, true, _) => "CREATE INDEX CONCURRENTLY",
            _ => unreachable!(),
        };
        if in_block {
            return Err(SqlError::new(
                "25001",
                format!("{command} cannot run inside a transaction block"),
            ));
        }
        if self.uses_temporary(&mut statement)? {
            return self.execute_temporary(statement).await;
        }
        let extended = matches!(self.ownership, Ownership::Implicit(_));
        if extended {
            // Parse and Bind opened this transaction, but no command has run.
            self.sync().await?;
        }
        let context = self.command_context();
        let mut db = self.lock().await?;
        let forbidden = || SqlError::new("0A000", "cannot reindex system catalogs concurrently");
        match &statement {
            Statement::ReindexTable(name, true, _) | Statement::ReindexIndex(name)
                if system_relation(name) =>
            {
                return Err(forbidden());
            }
            Statement::ReindexScope(ReindexScope::System(_), true) => return Err(forbidden()),
            Statement::ReindexScope(
                ReindexScope::Database(Some(name)) | ReindexScope::System(Some(name)),
                _,
            ) if name != &db.catalog.database_name => {
                return Err(SqlError::new(
                    "0A000",
                    "can only reindex the currently open database",
                ));
            }
            Statement::ReindexScope(ReindexScope::Schema(name), concurrent) => {
                db.catalog
                    .check_reindex_schema(name, context.role_oid.unwrap_or(10))?;
                if *concurrent && name == "pg_catalog" {
                    drop(db);
                    let mut warning = SqlError::new(
                        "0A000",
                        "cannot reindex system catalogs concurrently, skipping all",
                    );
                    warning.warning = true;
                    self.notices.extend(self.settings.warning(warning));
                    if extended {
                        self.start_extended_command().await?;
                        if let Ownership::Implicit(tx) = &mut self.ownership {
                            tx.executed = true;
                        }
                    }
                    return Ok(Output::command("REINDEX"));
                }
            }
            Statement::ReindexScope(..) => {
                return Err(SqlError::new(
                    "0A000",
                    "database-wide reindex is unsupported",
                ));
            }
            _ => {}
        }
        let mut working = db.catalog.clone();
        let mut notices = Vec::new();
        let output = if let Statement::ReindexScope(ReindexScope::Schema(name), concurrent) =
            &statement
        {
            let targets = working.reindex_targets(name)?;
            let generation = db.generation;
            drop(db);
            let concurrent = *concurrent;
            let (candidate, staged) = tokio::task::spawn_blocking(move || {
                let mut staged = Vec::new();
                for target in targets {
                    context.check_timeout()?;
                    engine::execute_with_notices(
                        Statement::ReindexTable(target, concurrent, false),
                        &mut working,
                        context,
                        &mut staged,
                    )?;
                }
                Ok::<_, SqlError>((working, staged))
            })
            .await
            .map_err(|_| SqlError::new("XX000", "schema reindex worker failed"))??;
            db = self.lock().await?;
            context.check_timeout()?;
            if generation != db.generation {
                return Err(SqlError::new(
                    "40001",
                    "catalog changed during schema reindex",
                ));
            }
            db.publish_transaction(candidate)?;
            notices = staged;
            Output::command("REINDEX")
        } else if matches!(statement, Statement::Rewrite(_, None)) {
            let identity = super::super::txid::Transaction::default();
            let output = engine::execute_with_context(
                statement,
                &mut working,
                super::super::EvaluationContext {
                    txid: Some(&identity),
                    ..context
                },
            )?;
            context.check_timeout()?;
            db.publish_transaction(working)?;
            notices = identity.take_notices();
            output
        } else if let Statement::Vacuum(target, ..) = &statement {
            let target = target.clone();
            let output = engine::execute_with_context(statement, &mut working, context)?;
            context.check_timeout()?;
            db.publish_transaction(working)?;
            // The staging clone no longer pins the committed row buffers.
            db.catalog.compact_rows(target.as_ref());
            output
        } else {
            // Stage index changes off-lock. Never replace a newer catalog with our snapshot.
            let name = match &statement {
                Statement::DropIndex(names, true) => names[0].clone(),
                Statement::ReindexTable(name, _, _)
                | Statement::ReindexIndex(name)
                | Statement::CreateIndex(_, name, ..) => name.clone(),
                _ => unreachable!(),
            };
            let retry = statement.clone();
            let identity = working.relation_identity(&name).map_err(|error| {
                if matches!(statement, Statement::DropIndex(..)) && error.code == "42P01" {
                    SqlError::new("42704", format!("index \"{}\" does not exist", name.name))
                } else {
                    error
                }
            })?;
            let generation = db.generation;
            drop(db);
            let (rebuilt, output, staged_notices, mut attempt) =
                tokio::task::spawn_blocking(move || {
                    let mut staged = Vec::new();
                    let attempt = super::super::txid::Transaction::default();
                    let context = super::super::EvaluationContext {
                        txid: Some(&attempt),
                        ..context
                    };
                    let output =
                        engine::execute_with_notices(statement, &mut working, context, &mut staged);
                    (working, output, staged, attempt)
                })
                .await
                .map_err(|_| SqlError::new("XX000", "index rebuild worker failed"))?;
            db = self.lock().await?;
            context.check_timeout()?;
            let (candidate, result) = if db.generation == generation {
                notices = staged_notices;
                (rebuilt, output)
            } else {
                // The snapshot is stale. Retry once on current rows under the publication lock.
                if db.catalog.relation_identity(&name)? != identity {
                    return Err(SqlError::new(
                        "40001",
                        "relation changed during concurrent index rebuild",
                    ));
                }
                drop(rebuilt);
                attempt = super::super::txid::Transaction::default();
                let context = super::super::EvaluationContext {
                    txid: Some(&attempt),
                    ..context
                };
                let mut latest = db.catalog.clone();
                let output =
                    engine::execute_with_notices(retry, &mut latest, context, &mut notices);
                context.check_timeout()?;
                (latest, output)
            };
            // A duplicate found by a concurrent unique build leaves a
            // catalog entry. Publish only that validated failure state.
            if result.is_ok()
                || result.as_ref().is_err_and(|e| e.code == "23505")
                    && candidate.invalid_unique_count() > db.catalog.invalid_unique_count()
            {
                db.publish_transaction(candidate)?;
            }
            attempt.complete(result.is_ok());
            notices.extend(attempt.take_notices());
            result?
        };
        drop(db);
        self.notices
            .extend(notices.into_iter().filter_map(|notice| {
                if notice.warning {
                    self.settings.warning(notice)
                } else {
                    self.settings.allows_notice().then_some(notice)
                }
            }));
        if extended {
            // Later commands before Sync are inside a pipeline transaction.
            self.start_extended_command().await?;
            if let Ownership::Implicit(tx) = &mut self.ownership {
                tx.executed = true;
            }
        }
        Ok(output)
    }
}
