# Change column compression policy

ALTER TABLE and ALTER MATERIALIZED VIEW resolve the relation before
validating a requested compression method. SET COMPRESSION changes the
column metadata independently of SET STORAGE. Existing physical locations
are frozen before changes. The storage policy path now handles varchar.

Live PostgreSQL matched 14 observations per WAL layout across restart,
including an invalid method, a missing materialized view, a reset to
default and plain storage. Recursive compression updates remain unsupported.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/alter_compression.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
