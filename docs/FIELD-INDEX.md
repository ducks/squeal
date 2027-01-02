# B-tree indexes on numeric row fields

Slice 1363 uses the existing ordered index projection for numeric fields on
direct composite column references. Attempting to rebuild an index on an
altered attribute encounters a descriptor version error if an old tuple
is present. An empty heap still reports the column dependency.

Each storage layout matched 13 observations including index creation,
catalog keys, insertion, sorted values, both dependency errors, reopen
and joint cleanup. The existing text predicate suite passed 16 comparisons
and two copies across two restarts. Partial index rebuild diagnostics,
unique indexes on composite fields and nested field keys remain outside
the supported subset.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/field_index.py
python3 tests/index_predicate_text.py
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
