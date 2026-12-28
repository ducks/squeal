# Extending enum types

Spec 112 supports ALTER TYPE for public enums with ADD VALUE, optional IF
NOT EXISTS, and optional BEFORE or AFTER a neighboring label. Duplicate
labels skipped by IF NOT EXISTS emit a notice with SQLSTATE 42710.

Each new label receives a distinct catalog OID. Existing values keep
their integer ordinals and inserted values may use fractional base-256
digits to sort between neighbors. PostgreSQL's float4 enumsortorder can
therefore be renumbered without changing stored rows, defaults or arrays.
The catalog validates both orderings on load.

An addition to a previously committed type is visible in pg_enum during
the transaction. Using its value before commit raises 55P04. A type
created in the same top-level transaction can use new labels immediately.
Squeal compares against the committed catalog and does not distinguish
creation within a savepoint from top-level creation. Legacy definitions
without label OIDs reject ALTER TYPE. The 128-label limit remains. Other
ALTER TYPE operations, including label renames, remain unsupported.

## Verification

With PostgreSQL 18.7 prepared, run
`cargo build --bin squeal && python3 tests/enum_add_value.py`.
The differential includes the upstream insertion and renumbering section,
catalog ordering, transaction rollback and stored rows. It compares each
server's label OIDs with its own earlier values and repeats native reads
after restart.

Standalone pg_regress enum matched through the insertion and renumbering
cases. The first difference was SET enable_seqscan. Later differences
include enum hash indexes and domains.
