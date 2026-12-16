# Idle-in-transaction session timeout

`idle_in_transaction_session_timeout` terminates a connection that waits for its
next frontend command while an explicit transaction is open or aborted. Zero,
the default, disables this timer. Positive values use the shared millisecond
setting parser and its supported integer/unit forms. SHOW, RESET, DEFAULT and
transactional SET/LOCAL scope follow the existing settings machinery.

The protocol arms an absolute deadline before sending ReadyForQuery with status
T or E. A complete frontend frame clears it. Receiving only part of a frame does
not reset or extend the deadline. The next ReadyForQuery starts a fresh deadline
using the then-current setting. As in the pinned PostgreSQL loop, extended-message
gaps without ReadyForQuery do not arm another idle timer. Sync inside an explicit
transaction does. An implicit extended cycle ends at Sync and does not become an
idle explicit transaction.

Expiration sends FATAL 25P03, `terminating connection due to idle-in-transaction
timeout`, and closes the connection without another ReadyForQuery. Squeal drops
its private transaction and extended-protocol state before attempting the fatal
write, releasing the database lock and abandoning uncommitted rows. This uses the
existing rollback-by-discard mechanism; independently published sequence changes
retain their existing nontransactional semantics.

## Separate limits

This timer does not measure statement execution, lock waits, COPY input time or
whole transaction lifetime. A connection outside a transaction is unaffected.
COPY remains an active command while waiting for input. `transaction_timeout` and
enabled `statement_timeout` remain unsupported.

The separate 30-second transport/frame deadline is unchanged. It can close a
connection before an idle timer configured above 30 seconds, or when this timer
is zero. That closure is a transport limit, not a claimed PostgreSQL idle-timeout
match. Socket writes retain their own deadline; idle expiry is enforced while
reading the next command, not by interrupting a blocked response write.

The shared setting parser supports integer values, octal/hex forms and integer
`us`, `ms`, `s`, `min`, `h`, `d` units, with ties-to-even conversion and a
0..2147483647 ms range. Fractional/exponent forms and startup options remain
explicitly unsupported. The database-wide serialized locking model is unchanged.

## Qualification

A paused-clock unit check covers absolute deadlines, clear/rearm, zero and the
separate transport cap. `tests/idle_transaction_timeout.py` compares eight setting
operations and 13 actual connection scenarios with PostgreSQL 18.7:

- Fatal expiry after an uncommitted write, an error, or a LOCAL setting.
- Partial command input that cannot extend the deadline.
- Extended Parse gaps, extended error/Sync, and implicit extended cycles.
- Repeated command activity that resets the idle period.
- Disabled timers, nontransaction idle, commit/local rollback and active COPY.

Each scenario verifies that a separate connection can read the table with no
uncommitted rows. Squeal restart verifies the rollback persisted. Fatal severity,
SQLSTATE, primary message and connection close are checked. Other successful
settings frames compare exactly; error comparisons exclude source locations.

Run `make test-settings-wire` inside the Nix shell. The unchanged dump now accepts
its first three settings and stops at line 13 on `transaction_timeout` (42704).
This is not a completed dump restore or application boot.

Qualification passes 254 Rust/22 Python tests, 95 specs, 2,074 SQL comparisons,
all wire/settings/transaction checks and unchanged ActiveRecord operations. The
lock-timeout comparisons also pass after sharing the numeric parser. See
[milestone evidence](../evidence/milestones/011b43-idle-transaction-timeout.json).
