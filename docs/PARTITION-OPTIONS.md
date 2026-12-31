# Storage options and indexes on partition leaves

CREATE TABLE PARTITION OF accepts the existing storage settings after
range, list, hash and default bounds. The settings go through ordinary
table validation, persistence and pg_class.reloptions. Squeal has no
background autovacuum worker. Explicit ANALYZE remains available.

CREATE INDEX on a partitioned table with existing children builds a
simple ordered index on each descendant in parent-first order. Compatible
unattached ordinary leaf indexes can be reused. Attached indexes share
the existing partition metadata and validation used by ALTER INDEX
ATTACH PARTITION. Catalog publication is atomic, and rollback reserves
the generated relation identities. ON ONLY keeps the previous behavior.

Recursive creation does not handle expression, partial or covering
indexes or reuse of an existing subpartition index tree. Independent
index removal and adding automatic secondary indexes to partitions
created later remain outside this slice.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/partition_options.py && python3 tests/partition_tree.py && python3 tests/relstats_locks.py && make lint'
TMPDIR=/tmp nix-shell --run 'python3 tests/partition_options.py && python3 tests/hash_partitions.py'
TMPDIR=/tmp nix-shell --run 'bash /tmp/sqstats.sh target/debug/squeal'
```

All 53 new comparisons matched PostgreSQL 18.7, including restart,
invalid fillfactor rejection, rollback and reuse of an existing child
index. The 53 partition tree, 48 statistics lock and 31 hash partition
observations matched as well. Lint passed.

The local driver uses the focused script in
[the relation statistics evidence](../evidence/milestones/613-restore-relation-stats.json).
It runs unchanged test_setup and stats_import in memory. Setup passed.
The first difference appeared after line 423 at the schema-qualified
sequence. The diff fell from 765 to 762 added and removed lines. This
slice does not add a whole upstream pass.
