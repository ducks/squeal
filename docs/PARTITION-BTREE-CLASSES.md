# Btree partition key classes

Resolve explicit LIST and RANGE operator classes against the index catalog. Reject missing point ordering, unknown or incompatible classes, and unsupported alternate orderings. Carry key positions through nested table definitions too.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_btree_classes partition_expression_checks deep_partitions create_table_options partition_options partition_keys partition_expression partitioned_persistence temporary_like hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 25 btree observations per WAL layout, nine related suites and lint passed. Squeal run pair-nvYo0p passed test_setup. The first create_table mismatch reached the four-column RANGE definition at line 286.

## Limits

Non-default orderings and per-key collation overrides require separate routing metadata. The next mismatch involves an oid_ops key, inlined SQL function and collation overrides.
