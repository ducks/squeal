# Bounded extended queries

Squeal accepts Parse, Bind, Describe, Execute, Close, Flush and Sync for the
unnamed statement and portal. Named statements and portals now use the same
path with [bounded retention and snapshots](NAMED-STATEMENTS.md). Real Ruby
`pg.exec_params` and `pg.exec_prepared` use these paths without SQL substitution.
Nonzero Execute row limits still fail with 0A000; suspension belongs to 007h2.

Parse resolves parameter types and result columns without evaluating rows or
publishing writes. Describe statement returns parameter OIDs and RowDescription
or NoData. Bind decodes values and result formats without executing the statement.
Describe portal returns result metadata in its selected formats. Execute sends
rows and completion, without sending another RowDescription. Flush does not
commit or send ReadyForQuery; writes to the socket are already unbuffered.

Boolean, int4, int8 and text support both text and binary input/output, including
NULLs and mixed per-value formats. Integers use signed network byte order.
Binary boolean accepts any nonzero byte as true, matching the reference receiver.
Text is UTF8 and rejects embedded zero bytes. Unknown parameter OIDs are inferred
from supported SQL contexts; unsupported nonzero OIDs return 0A000.

Input frames remain bounded at 1 MiB before allocation. Checked readers reject
truncated fields, extra bytes, invalid lengths and inconsistent format counts.
Declarations and format arrays are capped at 128. Existing SQL, value, row and
catalog limits remain in force. These are payload limits, not a total RSS bound.
Invalid outer framing closes the connection; recoverable extended-message errors
abort the transaction and discard messages until Sync, including simple Query.
Terminate still ends the session while discarding.

## Lifetimes and transaction effects

Replacing or closing the unnamed statement preserves a previously bound portal.
A new Bind replaces that portal. Successful implicit Sync removes the portal
but retains the statement. Explicit-block Sync retains its portal. Errors and
transaction-exit commands remove transaction-scoped portal state immediately.
Executing an exhausted SELECT returns SELECT 0; repeating a non-row command
returns 55000 and aborts the cycle rather than rerunning a write.

The [session ownership model](EXTENDED-TRANSACTIONS.md) controls commit, abort,
BEGIN promotion and durable publication. Parse-only transaction ownership is
distinguished from actual execution for COMMIT/ROLLBACK warnings. Failed blocks
allow transaction-exit preparation and execution. Empty preparation and NoData
description are also allowed there; binding an empty statement still fails.

SELECT statements retain syntax, original parameter declarations and expected
metadata. Portals capture referenced-table snapshots at Bind. Execution
reanalyzes against that snapshot with the original declarations, preserving
inference order, and rejects changed parameter/result shapes. INSERT plans retain
their target schema signature. Statements do not retain table rows; their SELECT
portals retain bounded snapshots until Close or transaction cleanup.
This is a bounded revalidation strategy, not PostgreSQL dependency tracking or a
general cached-plan implementation.

## Deliberate remaining gaps

- Portal suspension and general dependency invalidation.
- ActiveRecord initialization, catalog discovery and session SET semantics.
- PostgreSQL optimizer phase parity: constant expressions that PostgreSQL folds
  at Bind may fail at Execute in Squeal. Parse/Describe still do not evaluate them.
- Simple Query mixed into an active unsynchronized implicit cycle is explicitly
  unsupported. Normal simple queries and explicit transactions continue to work.
- Complete error wording/positions and all malformed-message precedence rules.
- COPY, cancellation, authentication breadth, TLS and remote readiness.

## Evidence

The [reference audit](EXTENDED-PROTOCOL-AUDIT.md) records 40 independent
PostgreSQL 18.7 conversations. Those are reference observations, separate from
Squeal's raw TCP tests and [real Ruby client qualification](RUBY-CLIENT.md).
The tests cover typed metadata, value formats, malformed frames, statement and
portal lifetimes, error discard, transaction effects and durable recovery.

```sh
nix-shell --run 'make test && make lint && make test-extended-wire && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
nix-shell --run '~/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
```

Final counts and raw run paths are retained in [status](STATUS.md). This client
milestone grants no additional unchanged upstream regression-file credit.
