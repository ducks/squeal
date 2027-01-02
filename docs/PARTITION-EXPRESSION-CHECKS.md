# Partition expression checks

Parse partition keys through the expression grammar. Check pseudo-types, constants, aggregates, windows, set-returning functions and subqueries. Resolve user SQL functions against catalog signatures before checking volatility. Treat grouped column references like ungrouped ones.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_expression_checks create_table_options partition_options partition_keys partition_expression partitioned_persistence temporary_like hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 28 expression observations per WAL layout, seven related suites and lint passed. In Squeal run pair-u75Hak test_setup passed and the first mismatch moved to the point key at line 257.

## Limits

General immutable routine routing and non-default operator classes remain unsupported. The next create_table mismatch concerns the missing point btree operator class.
