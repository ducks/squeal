# Inlined SQL partition keys

Inspect the compiled integer SQL program for a single input plus an integer constant. Use checked addition on the input and preserve its NULL value. Track the referenced function OID for key deparsing and DROP dependency errors. Revalidate the compiled offset against persisted metadata during recovery.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_sql_key partition_ordering range_substring partition_constraints partition_btree_classes partition_expression_checks deep_partitions create_table_options partition_options partition_keys partition_expression partitioned_persistence temporary_like hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 16 observations per WAL layout, thirteen related suites and lint passed. Squeal pair-VSqOjr passed test_setup. The first create_table mismatch advanced to the implicit table row type on line 342.

## Limits

Inlined arithmetic supports one integer input. Other function programs are rejected. The next mismatch involves a composite LIST key referring to its own table row type.
