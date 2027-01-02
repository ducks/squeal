# Unique C-collated integer casts

Unique expression keys encode a signed int4 as decimal text. The stored
expression supplies the C collation, text operator class, column name and
duplicate detail. Numeric key metadata also describes arithmetic result
types to pg_attribute and pg_index.

Both WAL layouts matched 17 PostgreSQL observations across restart,
including definition rendering, catalog fields, nulls and duplicate key
diagnostics. This supports direct int4 casts with explicit C collation.
Other collations and compound inputs remain outside this slice.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/collated_index.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
