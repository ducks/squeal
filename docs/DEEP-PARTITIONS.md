# Nested scalar partitions

Slice 657 supports paths through up to eight scalar LIST and RANGE
partitioning keys. The limit bounds recursive batch routing and rejects
overdeep or cyclic paths during recovery. A direct insert must satisfy
every bound on its path. The same checks apply to restored rows, including
a default branch at an intermediate level. A new range must leave all
rows under a partitioned default in place. Only standalone leaves may
have reordered columns.

Parent scans visit scalar branches in bound order. DROP TABLE and TRUNCATE
share a traversal that includes the full partition subtree. The existing
rules for ordinary inheritance still apply.

## Verification

From this worktree with the pinned PostgreSQL 18.7 cache available, use
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`
and run the following commands.

```sh
cargo build --bin squeal
for f in deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 45 nested partition observations matched PostgreSQL in each WAL
layout, including after restart. A native check routed a row to a leaf
at depth eight and rejected a ninth level. Changing only the top-level
key in that leaf and recomputing the checkpoint checksum caused startup
to reject the misplaced row. All ten related suites passed. Lint passed, as did
512 Rust tests (six ignored) and 26 Python tests.

In the focused unchanged upstream run, test_setup passed. The insert
diff fell from 522 to 481 added and removed lines excluding headers.
The first mismatch follows line 542, where hash partition routing is
missing. The insert_conflict diff changed from 521 to 520 lines.
Both files still fail and no overall score change is claimed.

## Limits

Nested multi-column bounds, reordered intermediate partitions and hash
routing are outside this slice. After dropping a sibling of a partitioned
default, PostgreSQL 18.7 can retain the previous constraint on a default
descendant in the same connection. The comparison of the newly admissible
row uses a fresh connection. Squeal evaluates the current catalog directly
and does not emulate that stale cache.
