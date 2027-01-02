# Typed LIST keys

Normalize Boolean and money bounds for equality with the stored scalar values. Accept typed bigint LIST keys and quoted assignment casts. Evaluate literal comparisons and an integer to_char expression with the SQL evaluator.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in typed_list_bounds list_bound_expressions partition_key_domains partition_row_pruning partition_row_type partition_expression partition_expression_checks partition_ordering partition_btree_classes partition_keys partition_constraints deep_partitions hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 40 typed LIST observations per WAL layout, twelve related suites and lint passed. Squeal run pair-9CcImq passed test_setup. The first create_table mismatch reached forbidden RANGE expressions on line 531.

## Limits

LIST definitions support one Boolean literal or comparison per declaration. Integer sets remain bounded to contiguous values. Locale support is limited to existing money input semantics.
