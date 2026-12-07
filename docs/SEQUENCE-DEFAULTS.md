# Sequence-backed column defaults

Slice 011b20 binds `DEFAULT nextval('sequence_name')` to an existing sequence's
internal identity. Qualified `pg_catalog.nextval` and quoted/public sequence
names use the same binding. These internal identities are not PostgreSQL OIDs.
The captured dump's explicit `::regclass` cast syntax remains separate work.

INSERT evaluates a default only when its column is omitted or explicitly DEFAULT.
Explicit values, including SQL NULL, bypass it. Defaults run once per attempted
row, with assignment conversion after allocation. Single-row and multi-row VALUES
have different PostgreSQL evaluation orders, which the executor preserves.
Single rows use table-column order. Multi-row VALUES evaluates supplied columns
in INSERT-list order, then omitted defaults in table-column order.
Prepared statement Parse, Bind and Describe do not allocate values.

Rows remain staged until the entire INSERT succeeds. Sequence allocations on
existing committed sequences persist independently, so a failing later row or
transaction rollback leaves gaps without publishing the attempted rows. A sequence
created inside the same transaction remains provisional and rolls back with it.
The shared sequence allocator retains the previous slice's durable publication,
cache bounds and storage-failure behavior.

Stored defaults reference stable identities. DROP SEQUENCE rejects a referenced
sequence; dropping its dependent table removes that dependency. Recovery validates
the dependency instead of resolving a reused name or executing the default.
Existing literal-default metadata remains readable.

## Current boundaries

COPY omitting a sequence-default column is rejected before entering COPY mode.
The current batch input conversion path cannot yet preserve PostgreSQL's row-by-row
allocation behavior when a later input value fails conversion. COPY supplying
every sequence-default column can still use the normal typed input path.

General volatile expressions, sequence calls as supplied INSERT expressions,
regclass OIDs/casts, SERIAL/identity shorthand, dependency CASCADE
and full PostgreSQL planning remain separate work. Supported INSERT expressions
must preserve constant-conversion errors before any default side effects. Effectful
INSERT accepts literal cast/unary chains and direct typed parameters. Parameter
casts or unary expressions are rejected before allocation because PostgreSQL's
custom and generic plans can evaluate those conversions at different stages.
The existing database-wide transaction lock and full-catalog WAL remain in use.

This is not qualification of a complete Discourse schema import, replay or boot.
The whole-file upstream score remains 2/235, not rerun for this slice.

```sh
nix-shell --run 'make lint test'
nix-shell --run 'cargo build --bin squeal && python3 tests/sql_differential.py --sequence-defaults-only'
nix-shell --run 'python3 tests/sql_differential.py'
nix-shell --run 'make test-storage test-wire test-extended-wire test-named-wire test-settings-wire test-transactions'
```

The unchanged ActiveRecord PostgreSQL adapter and Ruby pg driver passed prepared
inserts using these generated defaults. IDs 10 and 11 were committed, a failed
two-row insert consumed 12 and 13 without storing rows, and the next successful
insert received 14. This qualifies adapter-level generated writes, not model
introspection, automatic INSERT RETURNING or a complete Rails application.

Qualification results and retained artifact hashes are in
[the milestone report](../evidence/milestones/011b20-sequence-defaults.json).

Post-creation SET/DROP DEFAULT is now qualified in [slice 011b21](ALTER-DEFAULTS.md).
