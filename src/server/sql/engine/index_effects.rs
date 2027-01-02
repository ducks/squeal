use super::*;
use crate::sql::{SearchPath, routines::DdlAction};

// Only an active index is protected when reindexing a single index.
// A table rebuild keeps every participating index active. Resolve nested
// functions afresh, in the restricted maintenance search path.
pub(super) fn run(
    catalog: &mut Catalog,
    target: &str,
    all: bool,
    context: EvaluationContext,
    notices: &mut Vec<SqlError>,
) -> Result<()> {
    let mut effects = Vec::new();
    for (owner, table) in &catalog.tables {
        if all && owner != target {
            continue;
        }
        for idx in &table.ordered_indexes {
            if !all && idx.name.as_ref() != target || idx.positions.is_empty() {
                continue;
            }
            let Some(routine) = &idx.routine else {
                continue;
            };
            let Some(effect) = routine.effect()? else {
                continue;
            };
            if context.role_oid.is_some_and(|actor| actor != 10) {
                return Err(SqlError::new(
                    "0A000",
                    "index DDL functions require owner maintenance",
                ));
            }
            let block = effect.resolve_index(&catalog.routines, SearchPath::Empty)?;
            let active = if all {
                table.index_names().any(|n| n == block.target.name)
            } else {
                target == block.target.name
            };
            effects.push((block, idx.positions.len(), active))
        }
    }
    if effects.is_empty() {
        return Ok(());
    }
    let mut staged = catalog.clone();
    let context = EvaluationContext {
        search_path: SearchPath::Empty,
        ..context.maintenance()
    };
    let mut work = 0;
    for (block, count, active) in effects {
        let DdlAction::DropIndex { conditional } = block.action else {
            return Err(limit("invalid index DDL action"));
        };
        if block.target.schema.as_deref() != Some("public") {
            return Err(
                block.with_context(SqlError::new("0A000", "expected a public index target"))
            );
        }
        if active {
            return Err(block.with_context(SqlError::new("55006",format!(r#"cannot DROP INDEX "{}" because it is being used by active queries in this session"#,block.target.name))));
        }
        for _ in 0..count {
            work += 1;
            if work > 4096 {
                return Err(limit("index DDL function limit exceeded"));
            }
            context.check_timeout()?;
            match index::drop(&mut staged, block.target.clone(), context) {
                Ok(_) => (),
                Err(e) if conditional && e.code == "42704" => notices.push(
                    block.with_context(SqlError::new("00000", format!("{}, skipping", e.message))),
                ),
                Err(e) => return Err(block.with_context(e)),
            }
        }
    }
    *catalog = staged;
    Ok(())
}
