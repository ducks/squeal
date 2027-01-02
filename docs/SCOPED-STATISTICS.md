# Resolve namespace visibility for scoped relations and statistics

Both WAL layouts matched fifteen PostgreSQL observations over both
search path orders and recovery. The statistics namespace and name are
derived from the qualified identity. pg_table_is_visible and regclass
rendering use the active path and preserve built-in catalog precedence.
The existing parser restrictions on quoted schema paths and prepared
unqualified regclass input remain.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/scoped_statistics.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
