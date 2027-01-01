# COPY progress and statement triggers

At d3d3de07 the unchanged PostgreSQL 18.7 `copy` file passes in the
in-memory release schedule. Three fresh databases running `test_setup`
and `copy` produced the same COPY output hash as the full schedule.
[Milestone 642](../evidence/milestones/642-copy-progress.json) records
the binary and output hashes, exact commands and focused run script.

## Behavior

A supported AFTER INSERT FOR EACH STATEMENT trigger reads the staged
table before publication. A trigger error discards the entire batch.
For COPY FROM, the current session can read the input type, relation,
bytes and processed, excluded and skipped row counts through
`pg_stat_progress_copy`. The first read captures a snapshot for the
transaction. An idle session in a new transaction sees no row.
INFO diagnostics still reach the client when client_min_messages
suppresses NOTICE messages.

The file also exercises [COPY input options](COPY-OPTIONS.md),
[physical table OIDs](TABLEOID.md), [reordered partitions](PARTITION-LAYOUT.md),
[remainder keys and random defaults](LIST-REMAINDER.md),
[unpopulated materialized views](MATVIEW-POPULATION.md),
[foreign object definitions](FOREIGN-DDL.md) and
[PL/pgSQL record queries](RECORD-INFO.md).

## Verification

Run from the repository root with the pinned reference build available.

```sh
cargo build --bin squeal
python3 tests/copy_progress.py
cargo build --release --locked --bin squeal --bin squeal-regress
target/release/squeal-regress run --engine squeal --server target/release/squeal --reference-build .cache/core-reference --in-memory --profile core-diagnostic --timeout-secs 3600
```

The focused test matched 38 observations against PostgreSQL, including
filtered and skipped input, file and pipe transfers, repeated reads in a
transaction, rollback, restart and trigger failure. The full run returned
exit 1 with 126 qualified passes, two direct failures (`insert` and
`insert_conflict`) and 107 blocked files.

## Limits

Progress visibility covers the local session at statement completion.
Cross-session monitoring during a transfer and COPY TO progress remain
outside this implementation. Statement triggers use the supported
PL/pgSQL subset and reject ON CONFLICT and non-bootstrap role contexts
outside the supported execution path. Foreign tables have local metadata
only. The in-memory schedule measures SQL compatibility and makes no
durability or isolation claim.
