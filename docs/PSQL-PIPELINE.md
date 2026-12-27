# Extended pipeline commands

Parse and Bind open a working transaction. The first execution still
counts as outside a transaction block for VACUUM, REINDEX CONCURRENTLY
and LOCK. After a successful command, LOCK can use the existing guard.
SAVEPOINT requires an explicit transaction. A Sync ends the implicit
block and clears error discard mode. A Flush leaves both intact.

A SELECT with an empty target list returns a zero-field RowDescription
and zero-field DataRow for each matching row. A utility with no result
set still reports NoData. Bind errors include the supplied parameter
count, prepared statement name and required count.

LOCK [TABLE] accepts a single public table in ACCESS EXCLUSIVE mode.
It uses the transaction's database-wide guard, so unrelated tables
also wait. Other lock modes and NOWAIT are outside this slice.

REINDEX TABLE rebuilds stored secondary indexes and rechecks uniqueness
from live rows. With CONCURRENTLY the rebuild runs on a snapshot outside
the database guard. If a concurrent commit invalidates the snapshot,
the server discards it and retries once under the guard on current rows.
A replacement table with the same name fails the identity check with
40001. Successful replacement assigns fresh index
OIDs and preserves comments. Both this operation and VACUUM commit before
later pipeline commands can fail.

## Verification

The commands in spec 074 include 25 differential observations against
PostgreSQL 18.7. They compare raw protocol payloads except for diagnostics,
which compare SQLSTATE and primary message. The test also checks that a
second connection times out on a held lock, index OIDs change on concurrent
replacement, a later Bind failure does not undo replacement, and the new
identities survive restart.

The unchanged standalone psql_pipeline regression on this branch still
requires enabled statement_timeout, primary key diagnostics, initially
deferred keys and INSERT RETURNING *. It has no prerequisite user tables.
