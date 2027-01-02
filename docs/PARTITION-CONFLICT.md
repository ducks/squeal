# Routed ON CONFLICT

Check the target arbiter before routing. Evaluate each proposed row once and
resolve the physical leaf with the same routing code as an ordinary INSERT.
Map the final row and target qualifier to leaf columns. Reuse conflict probing,
filter evaluation, RETURNING projection and atomic batch execution. Track
affected rows by relation identity and physical slot so unrelated partitions
can update their first row within one command. Check partition constraints
before publishing an updated row.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_conflict conflict_alias conflict_batch conflict_explain insert_visibility writable_insert returning_constant copy_stream trigger_writes trigger_assignment returning_whole returning_tableoid insert_returning partition_privileges list_offset absolute_range insert_cte text_range character_list attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

All 23 routed observations matched on each WAL layout. The other 34 suites
and lint passed. The unchanged focused run passed test_setup and insert.
insert_conflict still differed by 507 changed lines.

## Limits

Routed triggers, rules, whole-row RETURNING and movement across partitions
remain unsupported. Partitioned UNIQUE constraint inheritance and invalid
partitioned index handling require separate work.
