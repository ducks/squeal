# Replacing partitioned columns

Apply a paired DROP and ADD COLUMN to a private catalog. Remove indexes
depending on dropped columns, remap surviving index slots, and append the
new nullable column across partitions. Validate the complete replacement
before publication.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in replace_column unique_attach integer_list unique_partition partition_conflict conflict_alias conflict_batch conflict_explain insert_visibility writable_insert returning_constant copy_stream trigger_writes trigger_assignment returning_whole returning_tableoid insert_returning partition_privileges list_offset absolute_range insert_cte text_range character_list attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

All 19 observations matched per WAL layout.
The integrated 772 and 773 tree passed lint and 39 differential suites.
The focused unchanged run passed test_setup and insert. insert_conflict
fell from 448 to 421 differing lines.

## Limits

The paired operation accepts a single plain nullable column addition.
Partition key removal, index expressions and dependent views remain
unsupported.
