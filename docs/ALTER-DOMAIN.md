# Changing column types on empty heaps

ALTER TABLE can move an existing column to a registered domain over its
base type. Schema qualification follows the table and domain separately.
An explicit USING expression returning int4range binds against the old
column layout. Even on an empty heap, missing column references and wrong
result types fail. Conversion has no input rows to evaluate.

The change runs through the staged column rewrite, including dependency
checks, statistics invalidation, TOAST metadata, validation and rollback.
Existing integer widening still supports populated tables. The new
conversions reject populated or indexed tables and tables with rules.
General expression rewrites, domain constraint evaluation on existing
rows and DDL inside function calls remain outside this slice.

```sh
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0; cargo build --bin squeal && python3 tests/alter_domain.py && python3 tests/column_rewrite.py && python3 tests/scoped_domains.py && python3 tests/scoped_alter_target.py'
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0; make lint'
```

All 38 comparisons per WAL layout matched PostgreSQL 18.7, including
rollback of type changes and statistics invalidation, qualified table and
domain identity, USING errors, writes and restart. Two additional native
checks per layout verified populated heaps reject these conversions.
The existing 16 column rewrite and 32 scoped domain comparisons also
matched. Scoped ALTER shadowing checks and lint passed. No upstream file is
credited by these comparisons.
