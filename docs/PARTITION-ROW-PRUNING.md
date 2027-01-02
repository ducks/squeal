# Composite row scan pruning

Register the integer row key type and reduce a composite equality against a constant to a NULL-safe comparison across fields. Remove unrelated children from the execution plan and deparse the chosen leaf and original condition for EXPLAIN.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_row_pruning partition_row_type partition_sql_key partition_ordering range_substring partition_constraints partition_btree_classes partition_expression_checks deep_partitions create_table_options partition_options partition_keys partition_expression partitioned_persistence temporary_like hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 42 pruning observations per WAL layout, fifteen related suites and lint passed. In Squeal run pair-u6NHAq test_setup passed and the first create_table mismatch advanced to domain dependency details at line 391.

## Limits

The supported predicate shape is a single equality against a typed record literal with direct parent columns or a whole-row reference. More general planning and composite input remain limited.
