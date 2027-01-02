# Changing a function's table row type

Slice 1358 updates registered table row descriptors atomically with a column
type change and clears cached routine bindings. Empty bytea columns can
change to text when no stored rows or index rewrites are required. A
stored dependent column still blocks the change. Both layouts matched
20 observations including before and after function arguments, results,
rollback and reopen. All 14 row-type column and 21 composite text checks
also matched per layout. Dropping registered attributes and rewriting
existing binary data remain outside the supported conversions.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/rowtype_alter.py
python3 tests/rowtype_columns.py
python3 tests/composite_text.py
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
