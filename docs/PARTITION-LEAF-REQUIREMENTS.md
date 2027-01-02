# NOT NULL on routed inserts

Allow routing and leaf triggers to run before checking inherited and local NOT NULL requirements. The existing physical leaf checks report the leaf name and the target column order.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_leaf_requirements partition_conflict partition_check_merge partition_local_columns partition_inherited_defaults  partition_key_comparators partition_overlap partition_expression temporary_partitions merge_inherited_checks no_inherit_definitions partition_constraints partition_row_type range_bound_expressions typed_list_bounds list_bound_expressions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 12 leaf requirement observations per WAL layout, related suites and lint passed. Squeal run pair-QhkFSp passed test_setup. The first create_table mismatch advanced to line 862.

## Limits

This change covers INSERT routing. UPDATE routing and more general trigger support are separate.
