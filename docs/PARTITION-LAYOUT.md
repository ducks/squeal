# Reordered list partitions

ATTACH PARTITION maps each parent column to the child's physical slot by
name and type. The mapping survives restart. Partition bounds, NOT NULL
requirements and attached index definitions use the same mapping. Parent
scans project the rows back into parent order.

The routing path builds the child tuple before invoking a leaf BEFORE
INSERT trigger. A skipped row does not contribute to the command count.
Changes to all leaves are staged together and validated before publication.

The comparison matched 29 observations on PostgreSQL 18.7, covering an
existing child row, a rejected bound, rollback, a rejected batch, a leaf
trigger, a partitioned index, direct and parent reads, restart and truncate.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/partition_layout.py'
TMPDIR=/tmp nix-shell --run 'make lint && for t in partition_options partition_keys partition_tree partition_truncate replica_constraints hash_partitions; do python3 tests/$t.py || exit 1; done'
```

Reordered hierarchies with parent foreign keys remain unsupported.
Routed leaf triggers cannot use AFTER or RETURNING. Leaf checks and
custom defaults remain restricted. This change alone leaves COPY FREEZE,
tableoid grouping and later sections of the upstream copy file failing.
