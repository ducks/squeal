# LIST bound expressions

Evaluate integer arithmetic in LIST bounds and coerce unknown strings against the partition key type. Preserve error positions for invalid expressions, incompatible partition strategies, duplicate defaults and overlapping bounds.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in list_bound_expressions partition_key_domains partition_row_pruning partition_row_type partition_expression partition_expression_checks partition_ordering partition_btree_classes partition_keys partition_constraints deep_partitions hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 35 expression observations per WAL layout, eleven related suites and lint passed. Squeal pair-wEHwV3 passed test_setup and advanced create_table to Boolean LIST keys at line 500.

## Limits

The integer list representation remains bounded to 128 consecutive values. Boolean and money assignments and general RANGE expressions require additional work.
