# Sequence ownership

Slice 011b22 implements `ALTER SEQUENCE sequence OWNED BY table.column`, qualified
`public.table.column`, and `OWNED BY NONE` for supported standalone public tables.
Quoted identifiers retain dots and case. Ownership does not require an integer
column and does not install a default or consume a sequence value.

Ownership and default references are separate dependencies. A table can own a
sequence while another table uses that sequence in a default. Dropping the owner
automatically removes its owned sequences, but first checks every surviving
table's defaults. Any surviving dependency rejects the whole drop before removing
rows, tables or sequences. Direct sequence drop still checks default references;
its ownership edge alone does not prevent deletion. NONE detaches the lifecycle
edge without changing defaults. Retargeting changes which table controls deletion.

All metadata changes and owner-table drops use normal transaction publication,
rollback, WAL and checkpoints. Ownership is keyed by stable internal sequence ID.
The owner is a table name and column index because rename, drop-column, inheritance
and partitioning are unsupported. Every supported drop removes its lifecycle edges
before a name can be reused. Sequence values keep their existing independent
allocation/rollback rules.

## Persistence and bounded snapshots

`ownership_format: 1` and `sequence_owners` are stored together. Older catalogs
without both fields migrate with no ownership edges; no prior release supported
ownership. Partial new metadata, unknown formats, missing sequences/tables or
invalid column indexes are rejected during decoding/validation. As with other
legacy migration, removing every marker cannot be distinguished from a genuine
older catalog; this is corruption checking, not tamper authentication.

Ownership metadata contributes to catalog memory accounting. Read-only SELECT
snapshots project an ownership edge only when both endpoints are retained. They
cannot execute DDL or publish catalog state, so this avoids copying unrelated
owner tables solely for a lifecycle relationship. The live persistent catalog
always retains and validates the complete ownership graph.

## Qualification and limits

`tests/sequence_ownership_cases.py` compares real PostgreSQL 18.7 results,
prepared utility execution, dependencies, retarget/detach and transaction behavior.
The storage suite covers WAL/checkpoint recovery, uncommitted changes, seven
corruption variants and migration of older metadata. Real unchanged pg/ActiveRecord
operations verify generated values, automatic deletion and detached survival.
Results and exact commands are recorded in [the milestone evidence](../evidence/milestones/011b22-sequence-ownership.json).

CREATE SEQUENCE OWNED BY syntax, other ALTER SEQUENCE actions, CASCADE, privileges,
custom schemas, system-column targets, SERIAL/identity, and full regclass/OID
resolution are not qualified by this slice. Unsupported forms must fail explicitly.
No Discourse import, replay or boot is claimed. See [the relation identity plan](REGCLASS-PLAN.md)
for the next gates before accepting the dump's explicit regclass expressions.
