# Varchar LIST and scalar RANGE conflicts

Bind varchar length and compare scalar range conflicts in bound order. Preserve lower and upper bound positions.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_overlap partition_expression temporary_partitions temporary_like temporary_set_queries partitioned_persistence mixed_hash_partitions hash_routing hash_partitions partition_constraints partition_row_type range_bound_expressions typed_list_bounds list_bound_expressions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 36 overlap observations per WAL layout, thirteen related suites and lint passed. Squeal run pair-DoYXDk passed test_setup. The first create_table mismatch advanced to line 722.

## Limits

Tuple overlap and varchar hashing remain separate.
