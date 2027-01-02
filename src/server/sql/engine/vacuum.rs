use super::*;

pub(super) fn clean(
    table: &mut Table,
    parallel: Option<u16>,
    context: EvaluationContext,
) -> Result<usize> {
    for index in &mut table.gin_indexes {
        index.flush();
    }
    if !table.brin_indexes.is_empty() {
        let pages = table.layout().allocated() / 8192;
        for index in &mut table.brin_indexes {
            index.vacuum(pages);
        }
    }
    let scans = context.scans.execution();
    let max = usize::from(
        parallel
            .unwrap_or(scans.maintenance_workers)
            .min(scans.maintenance_workers),
    );
    let threshold = scans.min_index_blocks as usize * 8192;
    let eligible = table
        .ordered_indexes
        .iter()
        .filter(|idx| idx.allocation() >= threshold)
        .count();
    // The leader owns every small index plus at least one eligible index.
    // Bound process-wide pressure even when the configured ceiling is high.
    let workers = max.min(eligible.saturating_sub(1)).min(8);
    let mut indexes = std::mem::take(&mut table.ordered_indexes);
    let mut jobs: Vec<Vec<&mut ordered_index::Definition>> =
        (0..=workers).map(|_| Vec::new()).collect();
    let mut next = 0;
    for index in &mut indexes {
        if index.allocation() >= threshold {
            jobs[next].push(index);
            next = (next + 1) % jobs.len();
        } else {
            jobs[0].push(index);
        }
    }
    let table_ref = &*table;
    let deadline = context.statement_deadline;
    let run = |job: Vec<&mut ordered_index::Definition>| -> Result<()> {
        for index in job {
            crate::sql::types::check_deadline(deadline)?;
            index.validate(table_ref)?;
            index.compact();
        }
        Ok(())
    };
    let result = std::thread::scope(|scope| -> Result<()> {
        let mut handles = Vec::new();
        while jobs.len() > 1 {
            let job = jobs.pop().expect("worker job");
            handles.push(
                std::thread::Builder::new()
                    .name("vacuum-index".into())
                    .spawn_scoped(scope, move || run(job))
                    .map_err(|_| SqlError::new("53000", "could not start VACUUM worker"))?,
            );
        }
        let mut result = run(jobs.pop().expect("leader job"));
        for handle in handles {
            result = result.and(
                handle
                    .join()
                    .map_err(|_| SqlError::new("XX000", "VACUUM worker failed"))?,
            );
        }
        result
    });
    table.ordered_indexes = indexes;
    result.map(|_| workers)
}

#[test]
fn compact_large_indexes_in_worker_and_leader_after_delete() {
    use crate::sql::run;
    let mut catalog = Catalog::default();
    for sql in [
        "CREATE TABLE t (id int)",
        "INSERT INTO t SELECT i FROM generate_series(1,800) i",
        "CREATE INDEX a ON t(id)",
        "CREATE INDEX b ON t(id)",
        "CREATE INDEX c ON t((7))",
        "DELETE FROM t",
    ] {
        run(sql, &mut catalog).unwrap();
    }
    let mut context = EvaluationContext::default();
    context.scans.min_index_blocks = 1;
    let table = catalog.tables.get_mut("t").unwrap();
    assert_eq!(clean(table, Some(3), context).unwrap(), 1);
    assert_eq!(clean(table, Some(3), context).unwrap(), 0);
    assert_eq!(table.ordered_indexes.len(), 3);
}
