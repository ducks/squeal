# Integer row partition keys

Resolve references to the local row type in LIST keys, normalize integer record literals and route composite rows including NULL fields. Apply leaf and default checks against the same key representation after restart.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_row_type partition_sql_key partition_ordering range_substring partition_constraints partition_btree_classes partition_expression_checks deep_partitions create_table_options partition_options partition_keys partition_expression partitioned_persistence temporary_like hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 40 row partition observations per WAL layout, fourteen related suites and lint passed. In Squeal run pair-jyzT4u test_setup passed and the next create_table mismatch was the composite EXPLAIN at line 348.

## Limits

Supports tables of integer columns with simple unquoted record fields, using either a whole row or an explicit same-order ROW cast. Composite query pruning is separate.
