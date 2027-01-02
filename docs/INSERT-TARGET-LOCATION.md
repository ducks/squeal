# Retain source position for missing INSERT targets

Direct INSERT targets now carry source location through name resolution.
This slice concerns missing relation errors in direct INSERT statements.

Both WAL layouts matched all 8 live PostgreSQL observations.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/insert_target_location.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
