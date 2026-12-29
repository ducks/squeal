# Initial transaction model

BEGIN (including BEGIN WORK and START TRANSACTION), COMMIT/END and ROLLBACK/ABORT
work over the supported in-memory SQL subset. ReadyForQuery reports I outside a
transaction, T inside one and E after a transaction error.

BEGIN acquires the database's exclusive mutex and clones the committed catalog.
Statements operate on this private working catalog. COMMIT publishes it in one
step. ROLLBACK drops it. Both rows and schema participate: table creation, drops
and inserts can be rolled back. INSERT remains statement-atomic inside and
outside explicit transactions.

SAVEPOINT stores up to eight nested catalog and session settings snapshots.
ROLLBACK TO restores the most recent matching snapshot, keeps it for reuse
and discards nested snapshots. RELEASE discards that point and its children.
Sequence advances survive rollback. With an active savepoint an error keeps
the lock and private state so ROLLBACK TO can recover from E.

Without a savepoint an error discards the working catalog, releases its lock, and marks an explicit
transaction aborted. Other sessions can proceed while its status remains E.
Further supported ordinary
statements return SQLSTATE 25P02. ROLLBACK clears the state; COMMIT in the aborted
state performs a rollback and returns a ROLLBACK command tag. Repeated BEGIN and
transaction-ending commands outside a transaction produce warnings, matching the
implemented PostgreSQL behavior. Invalid UTF8 query text also aborts a transaction.

## Serialization and disconnects

Only one statement or explicit transaction operates on a database at a time.
Readers and writers on other sessions wait, including readers of unrelated tables.
They cannot see the private working catalog. A waiting transaction takes its
snapshot only after acquiring the lock. Different configured databases have
separate mutexes and catalogs.

Lock acquisition follows the session's `lock_timeout`: zero (the default) waits
without a lock timer; a positive value bounds each acquisition. A timeout returns
55P03 without publishing a mutation. See [lock timeouts](LOCK-TIMEOUT.md).
The [idle-in-transaction timeout](IDLE-TRANSACTION-TIMEOUT.md) can terminate idle
open/aborted transactions with FATAL 25P03 and release their private state.
The separate 30-second frame deadline still applies to all idle connections. Disconnect, malformed/fatal
protocol messages, task cancellation and shutdown drop the transaction state and
release its lock without publishing the private catalog. A disconnected session
waiting for a lock holds no catalog lock; it is cleaned up when a configured wait
times out, a response detects disconnect, or its task is cancelled. With zero,
disconnect is not detected while acquisition is pending. Connection limits and
shutdown cancellation remain in effect. This is a coarse serialized model, not
PostgreSQL MVCC or table/row-level locking. SQL isolation-level declarations,
read-only/deferrable modes, transaction chaining and multi-statement
query messages are explicitly unsupported.

Catalog cloning copies metadata and shares immutable row collections. Appending
to a shared table copies that table's rows first; rollback and retained portals
keep their original values. Logical memory budgets still charge all retained
values, regardless of sharing. With --data-dir, writes
are synced to WAL before publication or acknowledgement; disk commits serialize
across the directory. An I/O failure blocks further queries in every database in
that directory until restart. The failed commit's outcome may be uncertain.
Without --data-dir, publication is in memory only. See [storage](STORAGE.md).

## Validation

`make test-transactions` runs seven real-TCP tests covering rows and transactional
DDL, commit/rollback, failed transactions, warnings, protocol states, blocked
readers, connection loss and unsupported forms. `make test-sql` compares a
persistent-session transaction script with reference PostgreSQL in addition to
214 independent SQL statements. Both exit status and client stdout/stderr match.
The script also verifies that an invalid pagination count aborts a transaction
and COMMIT rolls back its pending writes.
It also verifies rollback after an evaluated COALESCE argument fails.
Additional NULLIF and GREATEST/LEAST scripts verify rollback after eager argument
evaluation errors.
Explicit-join scripts also check visibility of pending inserts and rollback after
an invalid ON expression.
The unchanged upstream boolean test still passes, preserving the 1/235 exact score.

## Upstream transaction diagnostic

The whole unchanged `transactions.sql` file was attempted through pg_regress:
`evidence/runs/1795804052701641164-3637076-squeal/`.
It failed as expected and is classified as
`upstream_diagnostic_missing_prerequisites`, never an exact compatibility score.
The diagnostic provisions an empty database, not the prerequisite schedule or
its tenk1 fixture. Expected output was not edited and the file was not truncated.

Observed blockers include smallint/real types and decimal expressions, pg_class
and other catalog queries, UPDATE/DELETE, temporary tables, SQL and PL/pgSQL
functions, aggregates, cursor behavior, savepoints, isolation/read-only settings,
prepared statements, chaining, and multi-statement query messages. Missing
prerequisite tables also affect later sections. The supported transaction state
machine is a milestone, not a pass of PostgreSQL's transaction regression file.

## Unsupported BEGIN isolation levels

BEGIN recognizes the READ COMMITTED, READ UNCOMMITTED and REPEATABLE READ
level names and rejects them with 0A000 before entering a transaction.
Malformed level names raise 42601. These diagnostics leave the session idle
and add no isolation modes.

In the Nix shell, `make test-transactions && python3 tests/predicate_locks.py`
passed nine transaction tests and matched 16 predicate-lock observations.
These checks include the existing SERIALIZABLE path. They do not establish
general concurrent isolation equivalence.
