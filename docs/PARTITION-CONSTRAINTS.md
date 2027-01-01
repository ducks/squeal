# Partition constraint definitions

Slice 666 adds pg_get_partition_constraintdef(oid). The function uses
the same relation snapshot as pg_get_partkeydef and renders predicates
only when requested. An ordinary table, a partitioned root, an unknown
OID or a default leaf with no applicable bounds returns NULL.

The renderer combines constraints from the root down to the requested
child. LIST predicates include NULL membership. RANGE predicates factor
out common tuple prefixes and use the first unequal column to compare
bounds. A default constraint negates the union of its sibling bounds.
HASH predicates refer to the actual parent relation OID and key columns.

New text LIST bounds retain the first occurrence of each value in SQL
declaration order. Default complements and scans still use bound order.
Older snapshots stored sorted arrays, so their original declaration
order cannot be recovered. The on-disk array shape is unchanged.

## Verification

With PostgreSQL 18.7 cached, use
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 64 observations matched PostgreSQL before and after restart under
each WAL layout. The hash predicate was also verified separately using
each server's assigned OID. All 13 related suites and lint passed, as did
512 Rust tests (six ignored) and 26 Python tests.

The unchanged focused test_setup passed. The insert diff fell from 457
to 350 added and removed lines excluding headers. The first mismatch
now follows line 618 on a single-column RANGE expression. The
insert_conflict diff remained at 523 lines. Both files still fail.

This covers the bound types supported by the router. Arbitrary partition
expressions, collation-specific output and the rest of ruleutils remain
outside the slice.
