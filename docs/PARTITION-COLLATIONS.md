# C and POSIX partition collations

Validate compatible child collation declarations against inherited types and coerce collated text and name literals into text range endpoints. Route C-collated text by byte order.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_collations partition_ordering partition_leaf_requirements partition_conflict partition_check_merge partition_local_columns partition_inherited_defaults  partition_key_comparators partition_overlap partition_expression temporary_partitions merge_inherited_checks no_inherit_definitions partition_constraints partition_row_type range_bound_expressions typed_list_bounds list_bound_expressions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 16 collation observations per WAL layout, related suites and lint passed. Squeal run pair-IRosOD passed test_setup. The first create_table mismatch advanced past line 991.

## Limits

Non-C locale comparators, arbitrary collation expressions and unrelated cast syntax remain unsupported.
