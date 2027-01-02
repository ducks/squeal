# Temporary foreign keys

Inline references between session tables use the normal key checks.
A table with ON COMMIT DELETE ROWS can reference a preserved parent.
A preserved child of a parent cleared at commit raises 0A000 before
the transaction publishes its changes, even for an empty child.
Cross-catalog references are unsupported. This slice does not add
automatic cascading drops or deferred constraints.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/temp_foreign_keys.py
python3 tests/temp_ctas.py
make lint
```

PostgreSQL 18.7 matched 50 observations per WAL layout, including
the error detail and restoration of the earlier session state.
The 17 temporary CTAS checks and lint passed.
