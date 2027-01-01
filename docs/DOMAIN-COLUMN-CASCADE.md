# Domain column dependencies

DROP DOMAIN CASCADE removes dependent trailing columns from an empty
plain table in the staged catalog. Surviving columns keep their numbers.
The operation discards statistics for removed columns and invalidates
cached descriptors. A restricted drop reports the qualified table name.

The PostgreSQL 18.7 comparison covers a table losing its only column,
a surviving leading column, notices, restriction, rollback and restart.
It matched 28 observations per WAL layout. The tests also check that
Squeal rejects populated tables and middle-column removal without
losing data or emitting a success notice. Domain range subtype and
schema cascade comparisons matched 19 and 31 observations respectively.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/domain_column_cascade.py && python3 tests/domain_range_subtype.py && python3 tests/schema_cascade.py && make lint'
```

The implementation omits physical placeholders for dropped trailing
columns. PostgreSQL preserves those slots in pg_attribute. Indexes,
inheritance, views and complex constraints can block this operation.
