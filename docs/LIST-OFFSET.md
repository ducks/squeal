# Integer expressions on LIST partition keys

Integer LIST partition keys accept addition of a constant and abs on an
int4 column. Each path checks arithmetic overflow, including direct leaf
writes and validation of default partitions. Existing remainder expressions
continue using their persisted positive divisor. A numeric LIST partition
can have another partition key on the child.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in list_offset absolute_range insert_cte text_range character_list attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

All 30 observations matched per WAL layout, and the 20 related suites
and lint passed. The unchanged run passed test_setup. insert still fails
with 29 changed lines, down from 39. Its first mismatch is column SELECT
privileges on a subpartition. insert_conflict still fails with 519 changed
lines, down from 521.

## Limits

Only a single int4 input is supported for additions and absolute values.
Multi-column LIST keys and arbitrary nested expressions remain unsupported.
