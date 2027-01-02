# Storage options on CREATE TABLE AS

CTAS carries the requested storage settings into table creation. The same
heap option validator checks names, values and duplicate settings. Options
retain identifier case and work with both populated and empty tables.

PostgreSQL matched ten observations on each WAL layout across restart,
including quoted option errors, ordinary fillfactor and WITH NO DATA.
This does not add unlogged CTAS or general table access methods.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/ctas_storage_options.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
