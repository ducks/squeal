# Statistics targets on unique expression indexes

ALTER INDEX stores a target on each expression key. The unique index
descriptor validates target values and positions during recovery. The
pg_attribute catalog reads the setting from the owning descriptor after
concurrent reindex and restart.

PostgreSQL matched 18 observations per WAL layout, covering reset, include,
plain key and invalid position diagnostics. Collecting expression values at
ANALYZE is a separate change.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/unique_statistics.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
