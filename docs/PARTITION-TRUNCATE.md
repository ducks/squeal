# Nested range partitions and keys

Slice 571 covers DDL and data integrity used by the partition portion of
PostgreSQL 18.7's `truncate.sql`. Inline primary keys that contain the partition
columns produce linked indexes on each new range or list partition. Root
inserts select explicit bounds first and send unmatched rows to the default
leaf. Adding a bound checks rows already in that leaf. Foreign keys declared
at the root check the rows in descendant partitions on both sides.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/partition_tree.py && python3 tests/partition_keys.py && python3 tests/partition_truncate.py'
TMPDIR=/tmp nix-shell --run 'cargo fmt && make lint'
```

Lint passed. All 53 partition tree, 10 partition key and 18 new routing and
constraint observations matched PostgreSQL 18.7.

The differential checks compare native results and failure SQLSTATEs with
PostgreSQL, including a native restart. A final native joint drop and recreation
checks that index, relation and default-partition names are reusable.

## Limits

Routing covers two levels of integer bounds. Direct inserts into partitions,
partitioned defaults and automatic cascades on ordinary DELETE remain outside
this slice. The parser records inline ON DELETE actions and the existing
DELETE path still reports unsupported actions explicitly when required.
TRUNCATE execution, tableoid projections and procedural functions are separate
work. These focused checks give no full upstream regression credit.
