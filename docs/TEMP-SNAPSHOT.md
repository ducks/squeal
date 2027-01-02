# Temporary catalog snapshots

Slice 868 binds the source of a persistent CREATE TABLE AS against the same combined catalog projection used by SELECT. Ownership checks and writes still target the shared staged catalog. All 16 PostgreSQL 18.7 observations matched, covering rollback, ordinary execution and snapshots that survive dropping both temporary tables. Temporary table data sources and arbitrary cross-catalog joins remain outside this change.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/temp_snapshot.py
python3 tests/temp_sequence.py
python3 tests/temp_cascade.py
make lint
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
