# Table row casts inside stored checks

Slice 1366 binds row constructors and literal casts to table row descriptors
during CREATE TABLE. Dependency discovery, CHECK naming, enforcement and
catalog recovery use the same typed expression parser. Row type changes
and drops are rejected while the constraint refers to its descriptor.

Both storage layouts matched 17 observations including passing and failing
inserts, multi-column and single-column constraint names, restart and
dependency errors. Fourteen existing composite CHECK and 13 row default
observations matched per layout. Arbitrary functions, casts to nested
composites and full expression deparsing remain outside this subset.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/row_check_casts.py
python3 tests/composite_checks.py
python3 tests/row_defaults.py
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
