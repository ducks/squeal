# Partition UNIQUE constraints

Simple UNIQUE constraints must cover every plain partition key. Creating a
child builds an equivalent index in child order and records its attachment.
A local partition column can have a separate UNIQUE constraint. Inference on
the root uses only root keys.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in unique_partition partition_conflict conflict_alias conflict_batch conflict_explain insert_visibility writable_insert returning_constant copy_stream trigger_writes trigger_assignment returning_whole returning_tableoid insert_returning partition_privileges list_offset absolute_range insert_cte text_range character_list attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

All 25 observations matched per WAL layout.
The integrated 770 and 771 tree passed lint and all 37 differential suites.
The unchanged focused run passed test_setup and insert. insert_conflict
fell from 507 to 448 differing lines.

## Limits

Deferrable constraints, INCLUDE columns, exclusion constraints, expression
partition keys and adding a constraint after children exist remain unsupported.
