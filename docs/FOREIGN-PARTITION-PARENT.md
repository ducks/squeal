# Resolve foreign partition parents before server lookup

Foreign default partitions require a partitioned parent before server lookup. Both WAL layouts matched eight PostgreSQL observations, including checking failed commands left no child after restart. Foreign partitions with a valid server still reject execution explicitly.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/foreign_partition_parent.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
