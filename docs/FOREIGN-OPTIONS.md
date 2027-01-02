# Project option text arrays and expose foreign metadata

Both WAL layouts matched sixteen PostgreSQL observations including
nonempty option arrays, values containing equals signs, bare names,
null arrays, restored foreign column and server metadata, and copied
check counts. The array constructor supports one text projection from
pg_options_to_table with a correlated input. Custom FDW options, nested
correlation inside that projection, null elements and standalone calls
as a general row source remain unsupported.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/foreign_options.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
