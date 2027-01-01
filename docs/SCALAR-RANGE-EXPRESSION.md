# Scalar RANGE expressions

Slice 671 uses the typed RANGE evaluator for a single int4 column plus
a signed int4 constant. Each boundary is stored as a one-element tuple,
with MINVALUE and MAXVALUE retained as sentinels. Checked addition runs
before choosing any partition, including the default. Missing-route
details show the computed value. Negative constants are rendered with
PostgreSQL's integer cast in key definitions and partition constraints.

This support is limited to a standalone partitioned root and ordinary
leaves. Arbitrary expressions, non-int4 input columns, unique keys on
expressions and reordered nested attachments are outside this slice.

## Verification

Use the pinned PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

The new suite matched all 38 PostgreSQL observations in each WAL layout,
including expression overflow, missing routes, direct leaf membership,
NULLs, rollback, rejected bound additions and restart. All 14 related
suites and lint passed, as did 512 Rust tests (six ignored) and 26
Python tests.

The unchanged focused test_setup passed. The insert diff fell from 350
to 338 added and removed lines excluding headers. The first mismatch
now follows expected line 620 on ALTER TABLE DROP without COLUMN.
The insert_conflict diff remained at 523 lines. Both files still fail.
