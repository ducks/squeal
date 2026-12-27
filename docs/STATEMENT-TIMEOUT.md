# Statement timeout

Statement timeout accepts integer durations with the same units and
rounding as lock timeout. Zero disables cancellation. SET LOCAL uses the
normal setting frame, so Sync restores the prior value after an implicit
pipeline transaction. Fractional and exponent inputs remain unsupported.

A simple query starts one monotonic timer. Extended queries carry it across
Parse, Bind, Describe and Execute, including client delays. Execute, error
recovery and Sync clear the deadline. A catalog wait observes the earlier
of the remaining statement timeout (57014) or lock timeout (55P03).

Execution checks the deadline cooperatively during expression evaluation,
row collection and before staged writes publish. It can overrun inside a
single expensive operation. A stalled COPY input is checked when data is
processed. Network reads, result delivery and durable commit are not
preempted. This is not a strict wall-clock bound on connection lifetime.

## Verification

Use the commands in spec 076. The PostgreSQL comparison in
tests/disabled_timeout.py covers parsing, reporting, resets, rollback,
lock contention, delayed Bind and Execute, delayed COPY rows, cancellation
and recovery. The pipeline comparison checks one-hour and two-hour local
settings across Sync. A paused-clock test verifies that time already spent
on a statement reduces the remaining wait for the database.

The earlier [disabled-only milestone](../evidence/milestones/011b41-disabled-statement-timeout.json)
records dump replay before enabled timers and [lock timeouts](LOCK-TIMEOUT.md).
That evidence is historical. Transport deadlines remain independent of
statement cancellation. Startup options still follow the server's existing
allowlist. Use SET, SET LOCAL or RESET in an established session.
