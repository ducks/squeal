# SQL prepared statements

PREPARE keeps typed SELECT, INSERT and mutation plans in session memory.
EXECUTE uses the same plan validation and execution paths as the extended
protocol. CREATE TABLE AS EXECUTE passes typed values into the SELECT plan
and supports temporary targets and WITH NO DATA. DEALLOCATE and DEALLOCATE
ALL remove session entries. Names survive transaction rollback. Sessions
are limited to 128 statements and 1 MiB of combined SQL source.

The simple query view pg_prepared_statements reports the SQL registry.
Protocol-level named statements are separate. The regtype[] metadata
columns expose text output and type OIDs. Array operations and binary
regtype[] are outside this slice. Parameterized executions count as custom
plans. Preparing queries over temporary tables remains unsupported.
pg_database exposes the active database and the bootstrap postgres entry
with template and connection flags. It does not list other configured stores.

Run `make lint test`, `cargo build --bin squeal`, `python3 tests/sql_prepare.py`,
`python3 tests/temp_ctas.py`, `python3 tests/path.py`,
`python3 tests/login_events.py` and `python3 tests/advisory_locks.py`.
The prepared statement comparison matched 46 observations against
PostgreSQL 18.7 including two sessions, DML, rollback, type inference
and CTAS. The unchanged pg_regress run with `--use-existing test_setup prepare`
passed both files. It needs the setup relations tenk1 and road.
