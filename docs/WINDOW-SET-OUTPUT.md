# Window values under set expansion

For an unordered window and a direct set target, introduce a derived relation over the filtered input. Keep private window columns in that relation and bind outer projections and ordering over the expanded rows.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in window_set_output unordered_windows ordered_lag window_arithmetic unnest_operators create_operator constant_set_order distinct_set_output distinct_set_keys select_distinct_on distinct_plan quantified_membership scalar_array empty_project_set post_group_series series_group_keys integer_function_targets series_contexts explain_nested_series nested_series explain_project_set explain_series ordered_project_set explain_series_expressions series_expressions series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 13 comparisons matched per WAL layout. All 36 suites, lint, test_setup, int8 and focused limit passed. Focused tsrf differed by 160 lines.

## Limits

Supports direct expressions over one source with no grouping, memberships or unions. Qualified source references across the derived boundary require separate scope handling. The focused replay supplies two independent indexes.
