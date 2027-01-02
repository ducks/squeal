# Unordered windows

Compute lag and count over the filtered partition before final sorting and pagination. Unordered lag reads the original row order. Update references to each window result in the final sort keys.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in unordered_windows ordered_lag window_arithmetic unnest_operators create_operator constant_set_order distinct_set_output distinct_set_keys select_distinct_on distinct_plan quantified_membership scalar_array empty_project_set post_group_series series_group_keys integer_function_targets series_contexts explain_nested_series nested_series explain_project_set explain_series ordered_project_set explain_series_expressions series_expressions series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 13 comparisons matched per WAL layout. All 35 suites, lint, test_setup, int8 and focused limit passed. Updated the old ordered_lag unsupported assertion to compare the newly supported query. Focused tsrf differed by 174 lines.

## Limits

Limited to single-column lag and count star over the empty window specification. Combining these with ordered windows or grouped expressions remains unsupported. The focused replay supplies two independent indexes.
