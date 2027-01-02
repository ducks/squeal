# Non-default partition ordering

Compare integer oid_ops keys as unsigned and apply byte ordering to explicit C and POSIX text collations. Check mixed-key overlap and defaults with the same comparator. Persist the order and expose it in key definitions, constraints and pg_partitioned_table.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_ordering range_substring partition_constraints partition_btree_classes partition_expression_checks deep_partitions create_table_options partition_options partition_keys partition_expression partitioned_persistence temporary_like hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 21 ordering observations per WAL layout, twelve related suites and lint passed. Squeal run pair-8O2ks0 passed test_setup and advanced the four-key CREATE to function volatility checks.

## Limits

Only range keys support these overrides. Custom classes and locale-sensitive comparisons remain unsupported. The next blocker is inlining simple SQL functions into partition keys.
