# Inherited column changes

ALTER TABLE RENAME COLUMN and ADD COLUMN recurse over ordinary inheritance
children, with or without an explicit star. ONLY rejects a change that would
leave a child out of sync. The executor stages all affected relations, checks
ownership and rejects incompatible types, duplicate destinations and renames
of a column inherited from a parent outside the operation.

ADD appends a nullable column to each heap and fills existing rows with NULL.
A compatible existing column merges in place. A shared descendant in a
diamond receives a single physical column and emits a merge notice on the
second path. The traversal stops at a merge because any descendants already
inherit the column. When local columns break the original inherited prefix,
the catalog stores the physical positions of the merged parent columns.
Recovery checks these offsets against names, types and nullability. Existing
prefix layouts retain their old storage representation.

New columns support text, boolean and smallint, integer or bigint without
defaults or constraints. The implementation rejects changes on partitioned
relations, typed tables and relations with triggers, rules or dependent
views. Renaming also excludes indexes, defaults and checks. UPDATE and
DELETE on inheritance parents remain unsupported.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/inherited_columns.py && python3 tests/inheritance.py && python3 tests/typed_tables.py && python3 tests/owned_relations.py'
```

The focused test takes the setup, ANALYZE, ALTER and UPDATE statements
from the pinned PostgreSQL 18.7 create_misc.sql. It compares catalog column
positions, notices, data, SQLSTATEs, rollback and new changes after restart.
It does not count as a full upstream file pass.

The append WAL and preallocated checkpoint runs matched 136 observations
each. A checkpoint with duplicate inherited positions failed startup.
The existing comparison suites matched 46 inheritance observations plus
20 after restart, 31 typed-table observations and 48 ownership observations.

The local ADD COLUMN unit regression now verifies a NULL backfill on a populated table, defaults on subsequent inserts, and unchanged catalog state after a duplicate column. This replaces the former empty-table restriction. In the Nix shell, `RUST_MIN_STACK=8388608 make test` passed 471 server, 10 runner and 26 Python checks with six server tests ignored.
