# Changing a named composite field type

Slice 1161 records an increasing generation for each changed field in
the persisted descriptor. FETCH compares the cursor's generation to
the changed fields present in each original record. Changing the type
of a later appended field leaves older, narrower records readable.
Changing an existing field to its own type also advances the generation.

Each storage layout matched 24 PostgreSQL observations across two server
starts, including rejection of direct table dependencies, rollback and
SQLSTATE 22P07. The 22 append observations per layout and 19 cursor
observations also matched. This covers direct composites in cursors.
Server log details, mismatch settings, migration of older unversioned
tuples and attribute options in system catalogs remain separate.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/composite_change.py
python3 tests/composite_append.py
python3 tests/cursor_composite.py
make lint
```

These checks cover a subset of attribute_version behavior. The full upstream
file remains unqualified.
