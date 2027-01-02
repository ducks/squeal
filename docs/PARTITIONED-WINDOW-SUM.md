# Partitioned sums of grouped counts

Compute grouped counts and project them as numeric values. Sort window input by partition and order columns. Accumulate all peers before assigning each running total, then apply the outer order and limit.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partitioned_window_sum cube_groups grouped_joins group_by group_plans group_views window_set_output unordered_windows ordered_lag window_arithmetic unnest_operators create_operator constant_set_order distinct_set_output distinct_set_keys select_distinct_on distinct_plan quantified_membership scalar_array empty_project_set post_group_series series_group_keys integer_function_targets series_contexts explain_nested_series nested_series explain_project_set explain_series ordered_project_set explain_series_expressions series_expressions series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 9 comparisons matched per WAL layout. All 42 suites, lint, test_setup, int8, limit and tsrf passed. Both unchanged limit and tsrf matched the pinned expected files.

## Limits

Supports a single sum of count star over simple projected partition and order columns with default ascending peer framing. Other frames and composite window expressions remain unsupported. The focused replay supplies two independent indexes for limit.
