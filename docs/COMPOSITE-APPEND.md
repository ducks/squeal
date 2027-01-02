# Adding attributes to composite types

Slice 1158 appends a typed NULL to each stored direct composite value
when a new attribute is added. An entirely NULL value remains NULL.
Changes and rebuilt indexes are staged together. Type ownership,
duplicate names, typed tables and descriptor limits are checked.
The test compared 22 observations on each of the append and preallocated
storage layouts, covering rollback, two additions, typed-table denial and
reopening data. All 51 existing composite range checks also matched
PostgreSQL in each layout.

Arrays of composites, dependent domains and ranges, stored defaults
and cascading changes to typed tables remain unsupported. This does
not implement attribute version metadata or adapt held cursors.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/composite_append.py
python3 tests/composite_ranges.py
make lint
```

These checks cover a subset of attribute_version behavior. The full upstream
file remains unqualified.
