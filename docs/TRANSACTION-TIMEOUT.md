# Transaction timeout contract

Squeal supports the disabled `transaction_timeout` state used by pg_dump. SHOW
returns `0`; SET/SESSION/LOCAL, RESET and DEFAULT use normal setting scope. The
shared integer/unit parser accepts values that normalize to zero, including `0ms`
and `500us`. Positive millisecond values fail with 0A000 before acknowledgement.
Invalid ranges and units retain the parser's error behavior. Fractional/exponent
forms and startup options remain unsupported.

There is no enabled transaction-lifetime timer in Squeal. This setting describes
the actual disabled state; it does not reuse the idle timer or promise active
execution cancellation. Lock waits, idle transaction expiration and transport
limits remain separate.

## Pinned PostgreSQL behavior

The PostgreSQL 18.7 source starts the timer at transaction start, including implicit
transactions. It covers active SQL, lock waits, COPY and idle time. Expiry is FATAL
25P04, `terminating connection due to transaction timeout`.

The assignment hook has stateful behavior: enabling a previously inactive timer
starts a new interval at assignment, while changing an already-positive value
does not reschedule an active timer. Setting zero disables it. Abort disables the
timer even if the failed transaction block remains open. Commit disables it before
RecordTransactionCommit; interruption inside durable publication cannot simply be
treated as a rolled-back statement.

Idle and statement timers are armed only when their configured intervals are
shorter than a positive transaction timeout. The current setting and the active
absolute transaction deadline therefore need separate representation.

`tests/transaction_timeout_reference.py` measures active autocommit SQL, cumulative
explicit lifetime, positive increases/decreases, disable/re-enable, abort, COPY,
commit and idle precedence on the pinned reference. These are reference observations
with zero Squeal compatibility credit. The COPY observation is deliberately
precise: the reference remains quiet past the deadline while blocked on input,
then sends FATAL 25P04 when input resumes and execution checks interrupts. The
initial immediate-expiration assumption failed; the final probe preserves this
observed delivery boundary. Commit-before-idle is tested; the durable commit
critical-section boundary above is a source finding, not a fault-injection result.
`make test-transaction-timeout-reference`
runs that audit separately from the settings differential tests.

## Enabled implementation gates

1. Represent a monotonic transaction deadline separately from SQL transaction
   timestamps, current GUC values and protocol idle deadlines. Cover implicit,
   explicit, preparation, error and end-of-transaction transitions.
2. Propagate cancellation through mutex acquisition, command reads, active COPY,
   parsing/execution loops and response production. An async timeout alone cannot
   safely preempt the synchronous Rust executor or its publication paths.
3. Define the commit boundary and disable cancellation before irreversible durable
   publication, preserving existing failure/uncertain-commit handling. Independently
   published sequence changes keep their nontransactional semantics.
4. Send FATAL 25P04 and release private work, locks, prepared portals and connection
   resources. Test expiry during active work, not just while waiting for a command.
5. Qualify timer changes, LOCAL rollback, errors, timer precedence and commit/crash
   boundaries against PostgreSQL before acknowledging enabled settings.

The current engine has direct autocommit execution/publication paths as well as
transaction-owned working catalogs. Both must participate; adding a timer only to
the explicit Transaction struct would miss valid execution paths.

## Disabled-state qualification

`tests/transaction_timeout_contract.py` compares supported setting forms, SHOW,
RESET, transaction scope and prepared execution with PostgreSQL. Enabled-value
rejection, failed transaction recovery and extended Sync recovery are checked
separately on Squeal. Unsupported syntax receives no parity credit.

Run `make test-settings-wire` inside the Nix shell. Full dump restore and actual
Discourse startup remain independent gates.

The focused run passes 71 setting/protocol comparisons. Four enabled values are
explicitly rejected and two fractional/exponent zero forms remain syntax gaps.
Eleven separate PostgreSQL lifecycle cases pass as reference observations only.
The strict original dump now stops at line 14 on client_encoding (42704).

Qualification passes 255 Rust/22 Python tests, 96 specs, 2,074 SQL comparisons,
all wire/settings/transaction checks and unchanged ActiveRecord operations. See
[milestone evidence](../evidence/milestones/011b44-transaction-timeout-contract.json).
