# Filter missing targets in conditional multi-table drops

Both WAL layouts matched nine PostgreSQL observations including notices for
missing tables and atomic failure for an invalid view target. Unconditional
multi-table drops keep missing-target errors. Mixing temporary and permanent
tables in one command remains unsupported.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/drop_if_many.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
