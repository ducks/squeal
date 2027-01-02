# UPDATE transition tables

The AFTER UPDATE trigger receives a NEW TABLE relation for one command.
Ordinary updates retain their updated rows. Conflict batches retain leaf
identities and row positions for changed rows, then map them into the target
column order. Evaluate triggers on the staged catalog before publication.
The transition relation uses a working source scoped to the SELECT.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in update_transition trigger_query_loop unique_only replace_column unique_attach integer_list unique_partition partition_conflict conflict_alias conflict_batch conflict_explain insert_visibility writable_insert returning_constant copy_stream trigger_writes trigger_assignment returning_whole returning_tableoid insert_returning partition_privileges list_offset absolute_range insert_cte text_range character_list attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 30 observations matched per WAL layout. The unit run passed 525 Rust
and 26 Python tests with six ignored Rust tests.
The integrated 775 and 776 tree passed lint and 42 differential suites.
The focused unchanged run passed test_setup and insert. The transition
notice matched PostgreSQL and insert_conflict went from 418 to 412
differing lines.

## Limits

Only AFTER UPDATE statement triggers with a named NEW TABLE are covered.
A transition scan requires one direct source. OLD TABLE, mixed row and
statement triggers during conflict batches, and partition-moving updates
remain unsupported.
