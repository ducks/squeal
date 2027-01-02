# Substring partition routing

Index mixed RANGE keys by evaluated values, including substr of a text column. Use character positions and lengths throughout row routing, leaf checks and restart. Preserve typed negative bounds in deparsed definitions. Reject ordinary inheritance from partitioned tables.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in range_substring partition_constraints partition_btree_classes partition_expression_checks deep_partitions create_table_options partition_options partition_keys partition_expression partitioned_persistence temporary_like hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 17 substring observations per WAL layout, eleven related suites and lint passed. In Squeal pair-Mv5n4c test_setup passed. The second mixed key, failed insert and complete leaf description matched create_table through line 338.

## Limits

Substring support covers nonnegative integer starts and lengths on a text column. The first remaining create_table mismatch still requires explicit ordering and SQL function dependencies.
