# Storing values of table row types

Slice 1355 binds direct row-type column references to the same stable
descriptor identities used by routines. Numeric attributes use existing
typed value validation. ALTER and DROP now identify dependent table
columns, including a reference to the row type of a partitioned table.
The comparison covered 14 observations per storage layout including
restart, numeric field access, failed DDL and joint cleanup. The 24
existing composite descriptor checks passed on each layout.

A fresh setup and alter_column_type replay matched the first dependency
case. Later CHECK and index expressions and row casts still differ.
Nested descriptors and automatic column migrations remain unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/rowtype_columns.py
python3 tests/composite_change.py
bash scripts/index-prerequisites.sh reference test_setup alter_column_type
bash scripts/index-prerequisites.sh target/debug/squeal test_setup alter_column_type
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
