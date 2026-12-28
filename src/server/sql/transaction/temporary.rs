use super::*;
use crate::sql::{
    parser::{Select, Source},
    relation::{RelationName, SearchPath},
};

pub(super) fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported temporary table operation")
}

#[derive(Default)]
struct Sources {
    local: bool,
    persistent: bool,
}

impl Sources {
    fn table(&mut self, session: &Session, name: &mut RelationName) {
        if session.is_temporary(name) {
            self.local = true;
            name.schema = None;
        } else {
            self.persistent = true;
        }
    }

    fn source(&mut self, session: &Session, source: &mut Source) {
        match source {
            Source::Table(name, _) | Source::Only(name, _) => self.table(session, name),
            Source::Join(left, right, ..) | Source::Using(left, right, ..) => {
                self.source(session, left);
                self.source(session, right);
            }
            Source::Derived(select, ..) | Source::Recursive(select, ..) => {
                self.select(session, select)
            }
            _ => {}
        }
    }

    fn select(&mut self, session: &Session, select: &mut Select) {
        for source in &mut select.sources {
            self.source(session, source);
        }
        for sub in select
            .memberships
            .iter_mut()
            .chain(select.unions.iter_mut().map(|(_, q)| q))
        {
            self.select(session, sub);
        }
    }
}

impl Session {
    fn local_catalog(&self) -> Option<&Catalog> {
        match &self.ownership {
            Ownership::Explicit(tx) | Ownership::Implicit(tx) => tx.temporary.as_deref(),
            _ => self.temporary.as_deref(),
        }
    }

    pub fn has_temporary_tables(&self) -> bool {
        self.local_catalog().is_some()
    }

    pub(super) fn is_temporary(&self, name: &RelationName) -> bool {
        let catalog = self.local_catalog();
        match name.schema.as_deref() {
            Some("pg_temp") => true,
            None => catalog
                .as_ref()
                .is_some_and(|c| c.contains_table(&name.name)),
            _ => false,
        }
    }

    // Route the entire statement to one catalog. A cross-catalog operation
    // must never silently target a shadowed permanent relation.
    pub(super) fn uses_temporary(&self, statement: &mut Statement) -> Result<bool, SqlError> {
        use Statement::*;
        let mut sources = Sources::default();
        match statement {
            Create(name, _, _, options) => {
                let temporary = name.schema.as_deref() == Some("pg_temp");
                for clause in &mut options.like {
                    if temporary != self.is_temporary(&clause.source) {
                        return Err(unsupported());
                    }
                    if temporary {
                        clause.source.schema = None;
                    }
                }
                if options
                    .parents
                    .iter()
                    .any(|parent| self.is_temporary(parent))
                {
                    return Err(unsupported());
                }
                if name.schema.as_deref() != Some("pg_temp") {
                    return Ok(false);
                }
                if options.space.is_some() || !options.serial.is_empty() {
                    return Err(unsupported());
                }
                name.schema = None;
                return Ok(true);
            }
            Drop(names) | Truncate(names) => {
                for name in names {
                    sources.table(self, name);
                }
            }
            Vacuum(Some(name), _) | Analyze(Some(name)) | Insert(name, ..) => {
                sources.table(self, name)
            }
            Explain(query) | Select(query) => sources.select(self, query),
            InsertSelect(name, _, query, ..) => {
                sources.table(self, name);
                sources.select(self, query);
            }
            Mutation(name, _, _, scope, queries) => {
                sources.table(self, name);
                if let Some(from) = &mut scope.from {
                    sources.source(self, from);
                }
                for query in queries {
                    sources.select(self, query);
                }
            }
            CreateAs(_, _, query, _) => {
                sources.select(self, query);
                if sources.local {
                    return Err(unsupported());
                }
            }
            CreateView(_, query, ..) => {
                sources.select(self, query);
                if sources.local {
                    return Err(unsupported());
                }
            }
            CreateIndex(_, name, _, crate::sql::parser::IndexKind::Hash { .. }) => {
                sources.table(self, name)
            }
            CreateIndex(_, name, ..)
            | AddCheck(name, ..)
            | AddPrimaryKey(name, ..)
            | DropConstraint(name, ..)
            | CommentRelation(name, ..)
            | AlterNotNull(name, ..)
            | AlterDefault(name, ..)
            | CreateTrigger(_, name, ..)
            | DropTrigger(_, name)
            | AlterSequenceOwner(_, Some((name, _)))
            | ReindexTable(name, _)
            | LockTable(name)
            | CopyFrom(name, ..)
                if self.is_temporary(name) =>
            {
                return Err(unsupported());
            }
            AddForeignKey(a, _, _, b, ..) if self.is_temporary(a) || self.is_temporary(b) => {
                return Err(unsupported());
            }
            _ => {}
        }
        if sources.local && sources.persistent {
            return Err(unsupported());
        }
        Ok(sources.local)
    }

    pub(super) async fn execute_temporary(
        &mut self,
        statement: Statement,
    ) -> Result<Output, SqlError> {
        let mut context = self.command_context();
        context.search_path = SearchPath::Public;
        let encoding = self.client_encoding();
        let slot = match &mut self.ownership {
            Ownership::Idle => {
                let _guard = self.lock().await?;
                &mut self.temporary
            }
            Ownership::Explicit(tx) | Ownership::Implicit(tx) => {
                tx.committed.available()?;
                tx.executed = true;
                &mut tx.temporary
            }
            Ownership::FailedExplicit => return Err(Self::aborted()),
        };
        // Never pass this catalog to Database::execute_working or publish.
        let mut working = slot.clone().unwrap_or_default();
        let output = engine::execute_with_context(statement, &mut working, context)?;
        crate::sql::encoding::check_output(&output, encoding, context)?;
        context.check_timeout()?;
        *slot = (!working.tables_empty()).then_some(working);
        Ok(output)
    }
}
