# Altering partition CHECK constraints

Merge exact matches on partition descendants and mark their existing identity inherited. Apply lists of CHECK drops on a staged catalog, then publish once all names and descendants validate.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_check_merge partition_local_columns partition_inherited_defaults inherited_definitions inheritance inherited_columns partition_key_comparators partition_overlap partition_expression temporary_partitions merge_inherited_checks no_inherit_definitions partition_constraints partition_row_type range_bound_expressions typed_list_bounds list_bound_expressions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 13 merge observations per WAL layout, sixteen related suites and lint passed. Repeated python3 tests/partition_check_merge.py with notice comparison enabled. Squeal run pair-X5tHGi passed test_setup. The first create_table mismatch advanced to line 837.

## Limits

Multiple drops mixing CHECK and other constraint types remain unsupported. Semantically equivalent expressions with distinct stored SQL do not merge.
