# Partition comparator diagnostics

Validate tuple range overlaps in comparator order and retain per-key endpoint locations. Use the text hash opclass for varchar keys and catalog links.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_key_comparators partition_overlap partition_expression temporary_partitions temporary_like temporary_set_queries partitioned_persistence mixed_hash_partitions hash_routing hash_partitions partition_constraints partition_row_type range_bound_expressions typed_list_bounds list_bound_expressions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 23 comparator observations per WAL layout, fourteen related suites and lint passed. Squeal run pair-SiOxgd passed test_setup. The first create_table mismatch advanced to line 765.

## Limits

Unrestricted expression hashing and collations beyond C and POSIX remain outside this work.
