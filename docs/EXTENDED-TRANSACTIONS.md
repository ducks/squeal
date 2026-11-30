# Extended-cycle session ownership

The internal session API distinguishes idle, implicit extended work, an explicit
transaction and a failed explicit transaction. It retains the existing serialized
database lock and working catalog; this is not MVCC.

Starting an extended command acquires ownership without publishing anything.
Successful ordinary writes remain private until Sync. An extended error drops
implicit work immediately. In an explicit block it discards the working catalog
and releases the lock while retaining failed status until COMMIT or ROLLBACK.

BEGIN promotes existing implicit work, including earlier writes, into an explicit
block. Sync leaves that block open. COMMIT and ROLLBACK finish their transaction
immediately, before Sync; subsequent work starts a separate implicit transaction.
Dropping a session discards unpublished work and releases its lock.

Preparation closures and owned INSERT plans use the same session boundary.
Parameters remain values, and publication still goes through the existing durable
store. A failed durable publication returns an error and poisons database access;
an uncertain commit cannot be retried as a successful COMMIT. An empty Sync is a
protocol boundary, not a database health check.

This is an internal session foundation. The server still rejects extended wire
messages. Discarding messages until Sync, Parse/Bind/Execute responses, retained
statement and portal lifetimes, and prepared utility routing in failed blocks
belong to subsequent slices. A simple query mixed into an active implicit cycle
is explicitly unsupported here pending its separate protocol implementation.
The Sync outcome accumulates whether ownership ended since its previous call;
the future protocol must also invalidate transaction-scoped state immediately
at errors and transaction-control boundaries, not defer all cleanup until Sync.

## Evidence

The [source plan and reference findings](EXTENDED-TRANSACTIONS-PLAN.md) distinguish
session ownership from message handling. Ten raw-wire reference cases and their
observer snapshots are retained in
[PostgreSQL evidence](../evidence/milestones/007f-transaction-reference.json).
They establish PostgreSQL behavior, not Squeal wire compatibility.

Direct Squeal session tests cover publication timing, promotion, abort recovery,
disconnect cleanup, real prepared writes, durable recovery and storage failure.
The storage-failure case keeps a valid WAL descriptor while removing its
checkpoint directory path. A resulting failure has an uncertain commit outcome;
the test requires fail-closed access rather than claiming the WAL was unwritten.

Validation commands and final results are recorded in [status](STATUS.md).
