# Zero-field composite types

Slice 1159 supports creating and restoring named composite types without
attributes. The test stores an empty record and a SQL NULL in one table,
compares their wire values, restarts the database and appends another
empty record. All ten observations matched PostgreSQL in each of the
append and preallocated layouts. The 12 existing base composite checks
also passed on each layout. Table-derived descriptors retain the existing
minimum width requirement. This test does not exercise later type changes.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/empty_composite.py
python3 tests/base_composite.py
make lint
```

These checks cover a subset of attribute_version behavior. The full upstream
file remains unqualified.
