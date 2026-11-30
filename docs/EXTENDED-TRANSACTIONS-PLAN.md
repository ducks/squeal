# Extended transaction ownership plan

Design for `007f-extended-transactions`, before `007g` adds message decoding.
This is source-grounded planning, not completed Squeal protocol behavior.
The reference observations below supplement the source audit. Pinned sources are PostgreSQL 18.7 under
`.cache/reference/postgresql-18.7/`.

## Existing boundary

`src/server/sql/transaction.rs` owns a database mutex and a private catalog for
explicit transactions. Outside BEGIN it publishes each successful write
immediately. `Session::fail` only marks an existing transaction failed.
`Database::publish` retains the existing fail-closed storage behavior when a
commit outcome is uncertain. Dropping a session drops its private catalog and
mutex guard without publishing.

`src/server/protocol.rs` currently handles only Q and X. Each Q emits
ReadyForQuery immediately. All other messages are fatal unsupported errors.
Reusing `Session::query` unchanged for Execute would commit writes before Sync,
so a subsequent Parse, Bind, or Execute error could not roll them back.

## Source rules to preserve

- `postgres.c`, `exec_parse_message` and `start_xact_command`: preparation itself
  starts transaction-command ownership, before execution. Later commands reuse
  it. After an Execute, pipelining promotes it to an implicit transaction block.
- `exec_execute_message`: ordinary successful execution sends CommandComplete
  without committing. Transaction-control statements finish their command
  immediately. CommandComplete is therefore not evidence of an implicit commit.
- Sync handling calls `EndImplicitTransactionBlock`, then
  `finish_xact_command`, then schedules ReadyForQuery. Sync does not commit an
  explicit BEGIN block.
- `xact.c`, `BeginTransactionBlock`: BEGIN can promote an implicit block into
  an explicit block, including earlier writes. It must not discard, commit, or
  clone away those writes. BEGIN inside an explicit block remains a warning.
- Top-level error recovery aborts the current transaction and cleans portals.
  An extended-message error sets `ignore_till_sync`, suppressing ReadyForQuery.
  `ReadCommand` clears that flag for Sync or Terminate. While discarding, even
  a simple Query is ignored. Flush only flushes output, never commits or emits
  ReadyForQuery. Lost message framing is fatal rather than recoverable discard.
- An error processing Sync does not reenter discard mode: Sync is explicitly
  marked non-extended before processing. Storage failure at this boundary must
  report an error and preserve the database's unavailable state.

## Bounded ownership model

Keep transaction effects in Session and message recovery in the protocol layer.
Use explicit ownership states rather than interpreting `transaction.is_some()`
as an SQL BEGIN block:

| Session state | Working catalog | At successful Sync | After SQL error |
| --- | --- | --- | --- |
| Idle | None | Remain idle | Remain idle |
| Implicit extended command/cycle | Private | Publish once if dirty, become idle | Discard working state, become idle |
| Explicit block | Private | Retain, ReadyForQuery T | Abort block, ReadyForQuery E at Sync |
| Failed explicit block | No usable working data | Retain failed status E | Remain failed |

Use the existing coarse database lock for this bounded implementation, starting
when a catalog-backed extended operation begins. Preserve the current timeout;
do not introduce MVCC or optimistic rebasing here. Release an implicit working
catalog and lock on error, not only when the client eventually sends Sync.
Failed explicit status must be represented separately from a usable private
catalog; retaining the lock until ROLLBACK would unnecessarily block peers.
The reference probe verifies that a second connection obtains an exclusive
table lock immediately after the error, before Sync or ROLLBACK. In `xact.c`,
`AbortCurrentTransaction` invokes `AbortTransaction` and its lock resource
release before retaining `TBLOCK_ABORT` as the persistent failed-block state.

Suggested internal operations (names are illustrative):

- `start_extended_command`: acquire/check catalog once and establish implicit
  ownership unless an explicit block already owns it. Never publish.
- Prepare/Describe: use that catalog immutably, returning owned plans and
  metadata. Validate failed-block restrictions, including the transaction-exit
  exception, without executing the utility statement.
- Execute: use the current private catalog, validate any schema barrier, stage
  writes through the prepared engine API, and mark dirty only on success.
- Execute BEGIN: promote implicit ownership to explicit ownership. Execute
  COMMIT/ROLLBACK: finalize that block immediately; a later statement before
  Sync begins a new implicit owner. A later error cannot undo the earlier
  explicit commit. Keep COMMIT of a failed block returning ROLLBACK.
- `extended_error`: discard implicit changes or mark explicit ownership failed;
  protocol sets discard-until-Sync for recoverable extended errors.
- `sync`: finalize only implicit ownership, preserve explicit status, return a
  fallible completion result before the protocol emits ReadyForQuery.
- Connection end: dropping all session and portal state rolls back uncommitted
  work. Socket read/write failure, timeout, Terminate, and task cancellation
  must share this cleanup behavior. No destructor should publish.

Do not expose a misleading ReadyForQuery status while an implicit command is
active. The normal status emission happens after Sync has finalized it. A
commit that failed during durable publication cannot be reported as a successful
Sync or made healthy by a later empty COMMIT.

Consume the transaction owner on a failed commit; do not leave it available for
an automatic retry. PostgreSQL's commit-error cleanup returns to idle rather
than retaining a failed explicit block. Squeal must separately preserve the
database's uncertain-commit poison. A later empty Sync may still resynchronize
the protocol and report I: ReadyForQuery describes transaction status, not
database health. Future data operations and COMMIT health checks must continue
to reject the poisoned database. ROLLBACK and connection cleanup must remain
possible without publishing or needing a healthy store.

Prepared statement lifetime is not transaction lifetime. Portals need cleanup
at transaction end and after errors; a prepared statement must not borrow the
catalog/guard or be discarded merely because a successful implicit Sync ended.
Wire statement/portal registries belong to 007g. For 007f, provide cleanup
outcomes or hooks so the later protocol layer can apply those lifetimes without
reimplementing transaction decisions.

## First implementation and tests

Limit 007f to Session ownership, supported BEGIN/COMMIT/ROLLBACK, and direct
session tests. Keep existing simple-query behavior passing. Add tests for:

1. Two successful writes are visible to the owner and publish only at Sync.
2. Prepare/bind/execute failure after an earlier write publishes nothing;
   a fresh cycle works after synchronization.
3. BEGIN followed by Sync remains T; error then Sync remains E; rollback ends
   it. BEGIN after implicit writes promotes and keeps those writes private.
4. COMMIT ends its block before Sync; a later failure only rolls back the next
   implicit transaction. ROLLBACK similarly creates a boundary.
5. Dropping a session before Sync removes all changes and releases ownership.
6. Storage failure at Sync preserves existing uncertain-commit handling and
   prevents subsequent successful operations until restart.

007g then adds discard-mode frame tests, response ordering, malformed framing,
Flush, and real client execution. Do not mark wire acceptance complete from
direct Session tests alone.

## Reference probes needed before locking API semantics

`tests/extended_transaction_reference.py` now records ten disposable PostgreSQL
18.7 cases in `evidence/runs/007f-transaction-reference.json`, including full
frontend/backend payloads and separate observer queries. Reproduce with:

```sh
nix-shell --run 'python3 tests/extended_transaction_reference.py > evidence/runs/007f-transaction-reference.json'
```

Measured findings:

- Two implicit inserts become visible only after Sync, which returns I.
- Parse failure (42703), Bind planning failure (22P02), and Execute failure
  (22012) all roll back earlier implicit writes. Q and Flush sent after the
  error produce no effects; Sync returns I; a subsequent cycle succeeds.
- BEGIN after an implicit insert promotes its ownership: repeated Sync returns
  T and neither earlier nor later inserted rows are externally visible. COMMIT
  makes both visible before its following Sync.
- An explicit block error returns E at Sync. A fresh extended Parse/Bind/Execute
  of ROLLBACK succeeds and Sync then returns I.
  Before that Sync, a second connection obtains an exclusive lock and reads
  zero rows, proving the failed explicit block already released its resources.
- COMMIT in a pipeline publishes preceding writes immediately; failure in a
  subsequent implicit transaction does not undo them. ROLLBACK likewise ends its
  transaction immediately, and a later failed cycle publishes nothing.
- Both socket close and Terminate after CommandComplete but before Sync roll
  back the insert. A second connection acquires an exclusive table lock and
  reads the empty table, confirming cleanup without erasing evidence.

The explicit `'bad'::text::int` reference expression fails at Bind, after
ParseComplete but before BindComplete, because planning folds the expression.
The Execute-error case uses a volatile `random()` denominator to prevent that
folding, and records BindComplete before the division-by-zero error. This is a
reference transaction probe, not a promise to implement random() in this slice.

Remaining probes and refinements:

Use a disposable pinned cluster and a small raw-wire client, since ordinary
`pg.exec_prepared` inserts synchronization and hides the interesting interval.
Record every frontend/backend message and inspect durable effects from another
connection after each boundary.

- Execute INSERT, Flush, then a failing Parse/Bind/Execute, then Sync: observe
  CommandComplete, no early ReadyForQuery, rollback, and recovery.
- Repeat inside BEGIN; verify E at Sync and the exact prepared ROLLBACK path
  permitted while failed, including Parse versus Bind restrictions.
- Execute INSERT then BEGIN then Sync; verify both pre-BEGIN and post-BEGIN
  writes remain part of the explicit block until its final COMMIT/ROLLBACK.
- COMMIT/ROLLBACK mid-pipeline, then another write and failure: verify effects
  before and after the boundary and notices for transaction control outside
  explicit blocks. Do not assume all implicit transaction-control notices match
  today's simple-query idle case.
- After an error, send valid Q, Flush, Close, then Sync: prove all are discarded;
  separately Terminate should exit without requiring Sync.
- Parse-only Sync and Bind-only Sync: measure statement/portal survival and
  transaction status. Test empty-query Execute and suspended portals separately
  before promising those lifetimes.
- Mix successful unsynchronized extended work with a simple Query; determine
  the transaction boundary and unnamed-state cleanup from source and reference.
- Disconnect or Terminate after CommandComplete but before Sync: verify rollback
  and immediate availability from another connection.

Fault-injected storage failures remain Squeal durability tests, not PostgreSQL
parity claims. Named statements, savepoints, COPY, cancellation, MVCC, and
general cursor execution are outside this bounded slice.
