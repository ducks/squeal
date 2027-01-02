# Simple CUBE aggregation

Group each input row by every subset of one to three column keys. For this width, cyclic prefix chains cover every subset once. Each retained group has its own aggregate state under a common memory limit. A missing dimension is distinct from a real SQL null in the grouping key. Empty input still contributes the grand total.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in cube_groups grouped_joins group_by group_plans group_views window_set_output unordered_windows ordered_lag window_arithmetic unnest_operators create_operator constant_set_order distinct_set_output distinct_set_keys select_distinct_on distinct_plan quantified_membership scalar_array empty_project_set post_group_series series_group_keys integer_function_targets series_contexts explain_nested_series nested_series explain_project_set explain_series ordered_project_set explain_series_expressions series_expressions series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 17 comparisons matched per WAL layout. All 41 suites, lint, test_setup, int8 and focused limit passed. Focused tsrf differed by 10 lines in one query.

## Limits

Supports one to three distinct simple column dimensions. Wider cubes, composite expressions, GROUPING and cube EXPLAIN are outside this slice. The focused replay supplies two independent indexes.
