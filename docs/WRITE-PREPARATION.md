# Nonexecuting write preparation

The supported INSERT VALUES path separates target resolution and expression
binding from row evaluation and publication. Preparation inspects the target
schema and binds every value expression without changing rows or durable state.
Description reports parameter types and no result columns for a non-returning
insert. Fixed declarations and variable inference use the same parameter rules
as their SELECT counterparts, with assignment target types providing context.

Execution validates supplied values and the current target schema, checks current
capacity, stages all resulting rows within the catalog payload budget, then
publishes those rows atomically to the working catalog. Existing Session ownership
still controls commit, rollback and durable publication. The prepared plan does
not publish WAL or acknowledge a transaction itself.

An owned plan contains bound expressions and a target schema signature, not a
copy of the target rows. It must reject incompatible or missing targets before
writing. This is a bounded internal interface, not PostgreSQL's long-lived cached
plan invalidation model. Rows inserted after preparation still count toward
execution-time capacity; preparation cannot freeze an old table snapshot.

Utility preparation stores supported syntax and reports NoData without running
CREATE, DROP or transaction controls. Execution still uses the real engine or
session path; describing BEGIN does not begin a transaction. General utility
analysis timing, SQL PREPARE, RETURNING, DEFAULT, INSERT SELECT, constraints,
conflict handling, extended messages and implicit extended transactions remain
outside this slice.

Target-list errors retain the existing SQLSTATE checks but do not yet match all
PostgreSQL wording and caret positions. Exact differential comparisons cover
assignment errors and runtime/binding precedence; the engine tests separately
cover malformed target lists. This slice does not claim complete diagnostics parity.

## Validation

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
```

Actual engine tests verify unchanged rows after preparation, binding errors before
runtime evaluation, atomic failures, parameter/schema metadata, changed targets,
current capacity and incremental memory bounds. Reference probes inspect real
PostgreSQL prepare/describe/execute behavior separately from the Squeal tests.
The [design](WRITE-PREPARATION-PLAN.md) and
[reference audit](WRITE-PREPARATION-AUDIT.md) record scope and phase distinctions.
The [32 reference observations](../evidence/milestones/007e-write-reference.json)
are PostgreSQL evidence, separate from Squeal qualification.
