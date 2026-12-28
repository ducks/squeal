use super::*;

impl Session {
    pub(super) async fn maintenance(
        &mut self,
        mut statement: Statement,
        in_block: bool,
    ) -> Result<Output, SqlError> {
        let command = match statement {
            Statement::Vacuum(..) => "VACUUM",
            Statement::ReindexTable(_, true) => "REINDEX CONCURRENTLY",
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
        let mut working = db.catalog.clone();
        let output = if let Statement::Vacuum(target, ..) = &statement {
            let target = target.clone();
            let output = engine::execute_with_context(statement, &mut working, context)?;
            context.check_timeout()?;
            db.publish_transaction(working)?;
            // The staging clone no longer pins the committed row buffers.
            db.catalog.compact_rows(target.as_ref());
            output
        } else {
            // Rebuild off-lock. Never replace a newer catalog with our snapshot.
            let Statement::ReindexTable(name, _) = &statement else {
                unreachable!()
            };
            let name = name.clone();
            let identity = working.relation_identity(&name)?;
            let generation = db.generation;
            drop(db);
            let (rebuilt, output) = tokio::task::spawn_blocking(move || {
                let output = engine::execute_with_context(statement, &mut working, context)?;
                Ok::<_, SqlError>((working, output))
            })
            .await
            .map_err(|_| SqlError::new("XX000", "index rebuild worker failed"))??;
            db = self.lock().await?;
            context.check_timeout()?;
            if db.generation == generation {
                db.publish_transaction(rebuilt)?;
                output
            } else {
                // The snapshot is stale. Retry once on current rows under the publication lock.
                if db.catalog.relation_identity(&name)? != identity {
                    return Err(SqlError::new(
                        "40001",
                        "relation changed during concurrent index rebuild",
                    ));
                }
                drop(rebuilt);
                let mut latest = db.catalog.clone();
                let output = engine::execute_with_context(
                    Statement::ReindexTable(name, true),
                    &mut latest,
                    context,
                )?;
                context.check_timeout()?;
                db.publish_transaction(latest)?;
                output
            }
        };
        drop(db);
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
