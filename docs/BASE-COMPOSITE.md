# Composite results with user-defined scalar fields

Named composite descriptors accept completed scalar types with supported
column layouts. Both declaration and recovery check the scalar layout.
Dropping a base type still used by a composite fails, including cascade
when removing dependent fields would require a descriptor rewrite.

A no-argument SQL set function can scan an ordinary public table if all
column names and types match its declared result in order. The binder
checks the live descriptor again before expanding the scan. Differently
named but positionally compatible results and arbitrary stored composite
values with custom scalar fields remain outside this slice.

In a Nix shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0 run

```sh
cargo build --bin squeal
python3 tests/base_composite.py
python3 tests/typed_tables.py
make lint
```

PostgreSQL 18.7 and Squeal matched on 12 observations for each WAL layout
across restart and 31 existing typed table checks. The unchanged
test_setup and create_type replay returned the expected function row.
The next difference was COMMENT ON TYPE. No full file gain is claimed.
