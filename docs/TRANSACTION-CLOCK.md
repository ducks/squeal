# Internal transaction clocks

Slice 011b26 supplies clock context as a prerequisite for timestamp defaults.
It adds no SQL clock function or timestamptz support. The remaining gates are in
[the timestamp-default plan](CURRENT-TIMESTAMP-PLAN.md).

Command time is wall-clock microseconds relative to PostgreSQL's 2000-01-01 epoch.
Conversion checks the finite timestamp range and floors submicrosecond values,
including times before the Unix epoch. Monotonic clocks remain for timeouts only.

The protocol captures time after reading a complete Query, Parse, Bind, Execute
or Describe message, after checking whether the message must be discarded, and
before awaiting a catalog lock. Other messages do not replace command time.
COPY retains the initiating command's epoch while subsequent data arrives.

A transaction retains its starting command time through implicit execution,
promotion to BEGIN, later commands and explicit Sync. Ending the transaction
discards that epoch. Statement time advances with subsequent command messages;
it is distinct from transaction time. Execution contexts carry both explicitly
and preserve them when adding relation-name context.

An aborted explicit transaction retains its original epoch until COMMIT or
ROLLBACK terminates the failed block. This does not change Squeal's existing
lock-release policy after errors. Wall-clock adjustments can move later command
timestamps backwards; they do not replace the epoch of an active transaction.

Internal callers provide `Session::start_message` when testing or supplying a
command epoch. Without a message, statement context stays absent; starting an
internal transaction captures a fresh wall-clock value before its lock wait.
There is no constructor-time or zero-valued fallback masquerading as a command.

Clock state is transient session state, not schema, a serialized default or a
durable allocator. It does not change row persistence or add date/time arithmetic.
Simple multi-command Query remains unsupported. Empty-query and serialized-lock
behavior retain their previous bounds.

Internal tests supply explicit command times while driving the actual session
state machine. Reference message timing is qualified separately against pinned
PostgreSQL. No SQL timestamp compatibility or full Discourse import/boot pass is
claimed by adding context fields alone.

Qualification passed 174 engine plus 7 runner Rust tests, including seven new
clock tests, 15 Python tests, 1,662 unchanged SQL comparisons, 69 storage tests,
all wire/transaction suites and the real ActiveRecord workflow. Commands, artifact
hashes and scope boundaries are in the
[milestone report](../evidence/milestones/011b26-transaction-clock.json).
