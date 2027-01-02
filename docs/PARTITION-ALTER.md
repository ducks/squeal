# Column changes across partition trees

Multiple ADD COLUMN actions run against one staged catalog. A failing
action leaves the entire schema and row data unchanged. DROP COLUMN on a
partition root visits each descendant in parent-first order, finds the
corresponding column by name, compacts the row and retains the old physical
attribute number. Each child rebuilds its column mapping after the rewrite.
The engine rejects key removal at any level. Column comments created after
a drop use physical attribute numbers, including LIKE comment copies.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_alter relation_comments column_rewrite rewrite_unique inherited_columns returning_tableoid character_list trigger_assignment partition_checks dropped_columns attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

The 44 observations matched on each WAL layout. All 25 related suites
and lint passed. The unit run passed 513 Rust and 26 Python tests with
six Rust tests ignored. Unchanged test_setup passed. insert still fails
with 160 changed lines, down from 192. Writable WITH syntax and scalar text
RANGE bounds are next. insert_conflict still fails with 521 changed lines.

## Limits

Multi-action ALTER supports a sequence of additions. Mixing alteration
kinds, dropping columns from indexed or checked partition trees, removing
commented columns and changing a partition in isolation remain unsupported.
