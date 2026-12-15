# Catalog-backed enums

Slice 011b37 adds immutable CREATE TYPE ... AS ENUM definitions in the public
schema. Enum columns and values have their own type identity and preserve label
declaration order. They are not aliases for text.

## Definitions and identities

Qualified, unqualified and quoted type names resolve against the transaction's
catalog, while built-in types retain their existing precedence. Definitions are
bounded to 128 enum types, 128 labels per type and 63 UTF-8 bytes per label/name.
Empty label lists and empty string labels are valid. Duplicate labels, invalid
labels and duplicate definitions fail explicitly. Oversized type identifiers are
rejected rather than implementing PostgreSQL's identifier truncation notices.

The existing durable OID allocator reserves enum type identities. An aborted
CREATE leaves its identity consumed, so recreation cannot reinterpret a prepared
reference to the old enum. OIDs may differ from PostgreSQL; tests verify each
server's wire metadata against that server's pg_type entry. PostgreSQL's physical
enum-member OIDs and automatic array type are not reproduced or advertised.

pg_type adds transaction-visible enum rows with typtype `e` and enum_in. A lazy
catalog cache is invalidated on creation/remapping; snapshots retain definitions
and include their metadata in memory budgets. The built-in inventory contains
32 types, including transient anyenum. There is no pg_enum relation yet.

## Typed values and execution

A value retains type OID, declaration ordinal and label. Membership is validated
against its definition. Equality and ordering use the enum type and declared
order, not lexical label order. Different enum types cannot be compared as one
type. Casts, defaults, COPY and prepared input use the same membership rules.
Text and binary enum wire payloads contain label bytes; binary values are not
member OIDs. Concrete enum metadata has length 4, regardless of label length.

enum_in(cstring,oid) returns transient anyenum metadata; anyenum_in rejects
nonnull input. anyenum has no binary input/output function, including for NULL
values. LIMIT 0 needs no output function. Pseudo types cannot become stored
columns. Generic polymorphic comparisons remain unsupported.

Context flows through binding, execution, COPY and sequence-default preflight.
Mixed sequence defaults support literal casts and direct typed enum parameters.
The existing restriction on casts around parameters in effectful INSERT remains.
Sequence calls in SELECT still require their existing standalone form.

## Durability and compatibility limits

Both WAL layouts, with checkpoint thresholds 1/1000, preserve definitions, type
identities, defaults and committed values across process crashes. Legacy catalogs
without enum metadata remain readable. Recovery checks registry bounds, identity
uniqueness, type references, label membership and ordinals. Enum rows bypass cached
validation proofs so changed WAL metadata cannot conceal a mismatch in retained
rows. A corruption test specifically changes a definition in a WAL delta whose
row operation is Keep.

Prepared references to an enum created in an aborted transaction fail closed,
including casts hidden behind boolean results and enum-to-text INSERTs. Tests
record this as Squeal behavior, not PostgreSQL automatic-plan-reparse parity.
Generic operator/cast diagnostics can still name the type as `enum`; cross-enum
operator checks claim SQLSTATE only. Unknown enum_in OIDs report an explicit
42704 rather than claiming PostgreSQL's internal cache diagnostic parity.

ALTER/DROP TYPE, enum arrays, enum CHECK expressions, enum ordering changes,
other user-defined schemas, domains and composite types remain unsupported.
Enums do not add index or constraint implementations.

## Original schema evidence

The dump's original ai_moderation_setting_type and hotlinked_media_status
CREATE TYPE statements now execute, followed by the unchanged dependent
ai_moderation_settings and post_hotlinked_media CREATE/COPY blocks. Both captured
tables are empty; populated behavior is qualified separately by generic tests.

The prerequisite-aware audit accepts 398 of 401 original table declarations.
Its scope differs from the previous 396/401 independent empty-catalog audit:
it loads the two original CREATE TYPE prerequisites first. The remaining three
tables require pgvector halfvec. Full catalog capacity, separate DDL/data import
and actual Discourse boot remain unqualified. The upstream whole-file score stays
2/235, not rerun for this slice.

See [milestone evidence](../evidence/milestones/011b37-enum-types.json) for commands,
counts and hashes. Local raw artifacts are in `evidence/runs/20261214-enums`.
