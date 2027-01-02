# Role-scoped INSERT diagnostics

A literal producer returning integer constants can feed a direct SELECT *
into a second granted INSERT target. Both relation permissions are checked.
Constraint failures print target columns supplied by the writer plus columns
visible via SELECT, omitting other defaults. Routing reports the leaf name and
the target column order.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in insert_visibility writable_insert returning_constant copy_stream trigger_writes trigger_assignment returning_whole returning_tableoid insert_returning partition_privileges table_grants init_privs role_membership schema_roles list_offset absolute_range insert_cte text_range character_list attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 34 observations matched per WAL layout. The source, Makefile and five
new test files were compared byte-for-byte with the preflight integration tree.
The stack through 743 passed lint, 35 differential suites, 522 Rust tests
and 26 Python tests. Six Rust tests were ignored. The focused unchanged
upstream run passed test_setup and insert. insert_conflict still differed
by 519 lines.

## Limits

Role-scoped writable consumers require a direct star projection with no
qualifications or clauses. General expression privilege checks and grant
options for column privileges remain unsupported.
