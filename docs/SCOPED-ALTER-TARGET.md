# ALTER TABLE target resolution

At cc5642f2, two heaps named x under search_path s,public exposed a
wrong-table write. SELECT read the row 2 from s.x. ADD COLUMN, RENAME
COLUMN and RENAME TO all changed public.x, which held the row 1.

The three commands now inspect the live path and catalog before making
changes. A matching custom schema ahead of public blocks the operation
with SQLSTATE 0A000. This includes separately stored series CTAS tables.
An unqualified target outside the search path produces 42P01. Explicit
public targets and lookup falling through to public remain usable.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/scoped_alter_target.py && python3 tests/relation_rename.py && python3 tests/schemas.py'
```

The Squeal regression verified both original OIDs, unchanged rows, explicit
qualification, transaction-local shadowing, separate CTAS storage and
successful public changes. The existing rename test matched 68 observations
against PostgreSQL 18.7 in each WAL layout. Schema comparisons and both
schema recovery runs passed.

This guard covers these three public-heap ALTER commands. Custom-schema
ALTER execution and general PostgreSQL search path expansion remain
outside the supported subset. There is no upstream file pass claim.
