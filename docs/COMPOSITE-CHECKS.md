# CHECK constraints on scalar composite fields

Slice 1356 binds direct scalar field references against the registered
type descriptor while compiling immutable CHECK expressions. Inserts,
updates, partition routing, constraint validation and recovery share that
binding. Fourteen comparisons per storage layout matched PostgreSQL,
including invalid INSERT and UPDATE, a blocked type alteration, restart
and removal of the check. The existing 14 row-type column observations
also passed in each layout. This does not accept arbitrary user-defined
functions or casts to user-defined types in stored checks.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/composite_checks.py
python3 tests/rowtype_columns.py
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
