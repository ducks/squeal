# Unary array operators

Register the anyarray variant of unnest as an operator implementation. Resolve prefix calls in the visible public operator catalog. Use normal set expansion and expose the unnamed PostgreSQL operator label. Verify creation, persisted execution and removal for independently named operators.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in unnest_operators create_operator constant_set_order distinct_set_output distinct_set_keys select_distinct_on distinct_plan quantified_membership scalar_array empty_project_set post_group_series series_group_keys integer_function_targets series_contexts explain_nested_series nested_series explain_project_set explain_series ordered_project_set explain_series_expressions series_expressions series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

The original 13 comparisons per WAL layout inadvertently repeated group key coverage. Slice 1031 replaces them with direct unary operator comparisons. All 32 suites, lint, test_setup, int8 and focused limit passed. Focused tsrf differed by 174 lines.

## Limits

Limited to unary anyarray unnest operators and supported array element types. The focused replay supplies two independent indexes.
