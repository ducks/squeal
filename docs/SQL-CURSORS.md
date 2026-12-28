# SQL cursors

DECLARE opens a transaction-local materialized SELECT result. FETCH supports
the next row, positive counts and ALL. CLOSE releases one or all cursors.
Rolling back to a savepoint removes newer cursors and preserves movement
and closures of older cursors. Each transaction holds at most 64 cursors and
32 MiB of charged results. There is no scrolling, holdability or lazy
execution. DECLARE currently rejects sessions with temporary tables.

After `cargo build`, `python3 tests/sql_cursors.py` matched 66 observations
against PostgreSQL. `make lint test` passed. Pinned pg_regress matched both
`test_setup` and `portals_p2` together in a fresh regression database.
The latter reads only onek and onek2 created during setup.
