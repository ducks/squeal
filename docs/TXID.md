# Transaction snapshots

Run `make lint test`, `cargo build --bin squeal` and `python3 tests/txid.py`.
PostgreSQL 18.7 pg_regress with `--use-existing txid` passed against a fresh
Squeal database. Both the upstream SQL and expected output were unchanged.
The paired test compares 42 observations including text and binary snapshots,
duplicate IDs, set projection, visibility boundaries, a PL/pgSQL exception
handler, commit, rollback and a client disconnect observed by another session.
The 14 catalog protocol comparisons in tests/catalog_cases.py also passed.

IDs are allocated lazily under a process-wide lock. Transaction guards record
completion after commit and abort on drop. History retains the highest 65536
completed IDs in memory and resets on restart. Stored snapshot values retain
their original IDs. The IDs have no guaranteed continuity across restarts.
Live transaction functions are supported for ordinary SELECTs on the shared
catalog. Temporary-catalog execution and other expression contexts have
limited access to the transaction guard.

The historical txid_snapshot type uses positive signed 64-bit IDs and
supports at most 8192 in-progress entries per input. txid_snapshot_xip
supports a single direct projection with no grouping, paging or DISTINCT.
PL/pgSQL support here covers a scalar PERFORM, a literal RAISE EXCEPTION and
a matching single-condition EXCEPTION handler with a literal RAISE NOTICE.
