# Partition column options

Resolve local defaults, CHECK and NOT NULL declarations against inherited columns. Keep partition attributes inherited, merging equivalent CHECKs and preserving local NOT NULL identity. Accept parenthesized scalar subpartition columns.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_local_columns partition_inherited_defaults inherited_definitions inheritance inherited_columns partition_key_comparators partition_overlap partition_expression temporary_partitions merge_inherited_checks no_inherit_definitions partition_constraints partition_row_type range_bound_expressions typed_list_bounds list_bound_expressions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 19 partition column observations per WAL layout, related suites and lint passed. Squeal run pair-EPk5B4 passed test_setup. The first create_table mismatch advanced to line 801.

## Limits

Only matching stored CHECK definitions merge. Adding matching CHECKs later and dropping several constraints together are separate work.
