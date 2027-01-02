# Partitioned table row descriptors

A partitioned relation can supply a composite column type regardless
of whether its partition expression uses an entire row. Keep row
descriptor registration independent of partition routing. Existing
layout restrictions on private or scoped row types remain.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/rowtype_columns.py
python3 tests/partition_row_pruning.py
python3 tests/rowtype_alter.py
make lint
```

Before the fix, combining column references with partition pruning
rejected CREATE TABLE account (y region) for a list-partitioned region.
Afterward all 14 column, 42 pruning and 20 alteration observations per
WAL layout matched PostgreSQL 18.7.
Lint passed.
