# Named statements and bound portals

Named Parse and Bind now use per-connection registries. Duplicate statement
names return 42P05; duplicate portal names return 42P03. Named statements survive
Sync, transaction completion and ordinary simple queries until Close or
disconnect. Closing a statement leaves already-bound portals usable. Closing a
portal permits a fresh binding without closing its statement.

Unnamed replacement remains independent of named entries. Simple Query removes
the unnamed statement/portal while preserving named statements; transaction
completion removes all transaction-scoped portals. Named and unnamed bindings
use the same parameter decoding, description and execution paths.

## Binding, snapshots and schema changes

Bind and statement Describe revalidate the supported schema without evaluating
expressions. Missing relations fail explicitly. A changed SELECT result shape
returns 0A000 rather than returning rows inconsistent with its description.
INSERT validates its target signature. Dropping and recreating an identical
SELECT schema permits a fresh binding to see the new rows.

SELECT Bind captures a private snapshot of its referenced tables, before any
Execute. Intervening inserts on the same connection do not appear in that
portal; a fresh binding sees them. The initial implementation copies referenced
tables after checking an aggregate budget. It deduplicates repeated references
to the same table and excludes unrelated tables. Scalar-only queries need no
table copies. Snapshot creation does not evaluate result expressions.
Bound SELECT portals also prevent DROP of their referenced tables with 55006,
including after execution completes. Close or transaction cleanup releases that
protection. The session keeps weak references to snapshots, so tracking their
use does not itself keep table data alive.

These snapshots preserve binding visibility within the existing serialized
transaction model. They do not establish MVCC or PostgreSQL's general dependency
invalidation and locking machinery.

An error in an implicit transaction drops its portals. In an explicit block it
releases executable plans, values and snapshots but retains portal identity and
shared result metadata until the block ends. Describing a failed SELECT portal
returns 25P02; a failed NoData portal remains describable. Close still removes
that registration. COMMIT/ROLLBACK or disconnect releases the remaining state.

## Bounds

- 64 statement registrations and 64 portal registrations per connection,
  including each unnamed slot.
- Names are at most 1,024 UTF8 bytes.
- 4 MiB total retained SQL source/declaration payload, counting each shared plan
  once and including plans pinned by portals after their statement is closed.
- 8 MiB aggregate retained parameter payload across portals.
- 64 MiB aggregate SELECT snapshot payload, checked before retaining table data
  and including conservative table/schema/row overhead.

Portals share their plan and column metadata. Immutable rows can also be shared
with the catalog, with copy-on-write preserving snapshot values; each snapshot
still pays its full logical payload charge. Limits return 54000; entries are
not silently evicted. These budgets and count limits bound retained structures,
not exact process RSS. Frame, SQL nesting, row and catalog limits still apply.

## Remaining portal work

Execute with a positive row limit is still explicitly unsupported. Slice 007h2
will add genuine resumable execution. The reference demonstrates that a first
row can be delivered before a later row raises an error, and that a snapshot
remains stable across executions. Eagerly evaluating an entire result and
returning slices would not preserve those semantics.

The parent 007h gate therefore remains in progress. Ordinary ActiveRecord
prepared calls use Execute with max_rows zero and can proceed to their own
initialization gate independently. See the [measured adapter audit](ACTIVERECORD-NEXT-GATE.md).

## Evidence

The [portal reference audit](STATEMENT-PORTALS-AUDIT.md) records independent
PostgreSQL observations. Squeal tests cover named reuse, duplicate handling,
Close, failed-block metadata, bound snapshots, schema changes and retention
limits. The real Ruby probe uses `prepare` and `exec_prepared`, including named
writes, rollback and recovery after duplicate names and dropped targets.
Commands, final counts and run paths are in [status](STATUS.md).
