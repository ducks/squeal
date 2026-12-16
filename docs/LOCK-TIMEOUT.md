# Configurable lock acquisition timeout

`lock_timeout` controls each attempt to acquire Squeal's database mutex. Zero,
the default, disables the lock timer. Positive values bound acquisition and return
SQLSTATE 55P03, `canceling statement due to lock timeout`, on expiry. A timed-out
waiter acquires no catalog and publishes no mutation. Already-held locks are not
subject to this timer; it is not an execution or transaction-duration limit.

This replaces the previous fixed 30-second acquisition guard. There is no hidden
30-second ceiling with zero or a larger configured timeout. Transport/frame
limits and connection limits are separate and unchanged. A disconnected waiter
with zero may remain queued until acquisition or task cancellation; acquisition
itself does not monitor the socket. Shutdown cancels session tasks.

Settings support SET/SESSION/LOCAL, SHOW, RESET and DEFAULT through the existing
transactional settings machinery. Failed assignments preserve the previous value.
Local overrides end at the transaction boundary, rollback restores the previous
session value, and new connections start at zero. Startup options for this setting
remain unsupported. No new ParameterStatus is emitted.

Input supports signed integer values, including PostgreSQL's octal and hexadecimal
integer forms, and case-sensitive `us`, `ms`, `s`, `min`, `h`, `d` units. Whitespace
around the value/unit is allowed. Microseconds round to the nearest millisecond,
with ties to even. Values must round into 0..2147483647 milliseconds. SHOW uses
the largest exact unit, or `0` when disabled. Fractional/exponent input forms are
explicitly unsupported (0A000); this is not the complete PostgreSQL GUC parser.

## Serialization boundary

Squeal still serializes the entire database. PostgreSQL normally acquires locks
at finer granularity, so which operations block can differ. Squeal may wait at
BEGIN or preparation before PostgreSQL would need a table lock. The timeout
implementation does not establish MVCC, deadlock detection, or row-level locking.
An explicit transaction already owns its database mutex, so it cannot encounter
another database acquisition during its ordinary statements.

## Qualification

Rust tests use the real mutex and Tokio's paused clock to check disabled waiting
past 30 seconds, timed-out writes with no rows, dropped acquisition futures, and
setting scope. The paused clock is a test-only dependency feature.

`tests/lock_timeout.py` compares settings and actual contention against PostgreSQL
18.7. An uncommitted DROP holds the table/catalog lock in each engine, and a second
connection exercises timed-out writes, Parse failure followed by Sync recovery,
and a disabled wait that succeeds after rollback releases the owner. Both engines
receive the same SQL for those contention cases. Successful frames compare exactly;
error/notice comparisons retain SQLSTATE and primary message, excluding source
locations. Unsupported input forms are recorded separately.

Run `make test-settings-wire` inside the Nix shell. Full dump restore and actual
Discourse startup remain independent gates.

The focused run passes 89 settings/protocol comparisons and the
contention cases on both real servers; three fractional/exponent forms are recorded
as unsupported. Timed INSERT and Parse each receive a fresh approximately 50 ms
wait budget in this run. This is a behavior check, not a performance benchmark.
The unchanged dump now accepts its first two settings and stops at line 12 on
`idle_in_transaction_session_timeout` (42704).

Qualification passes 253 Rust/22 Python tests, 94 specs, 2,074 SQL comparisons,
all wire/settings/transaction tests and unchanged ActiveRecord operations. Storage
format and catalog persistence are unchanged; the full storage suite was not rerun
for this slice. See [milestone evidence](../evidence/milestones/011b42-lock-timeout.json).
