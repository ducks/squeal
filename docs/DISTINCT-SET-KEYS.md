# DISTINCT ON and generated keys

Sort expanded rows when a generated value contributes to a DISTINCT ON key or explicit sort. Use partition sort for tie ordering and evaluate the implicit order over expanded input.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in distinct_set_keys select_distinct_on distinct_plan quantified_membership scalar_array empty_project_set post_group_series series_group_keys integer_function_targets series_contexts explain_nested_series nested_series explain_project_set explain_series ordered_project_set explain_series_expressions series_expressions series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 13 comparisons matched per WAL layout. All 28 suites, lint, test_setup, int8 and focused limit passed. A temporary directory cleanup interrupted initdb, so I reran the last three suites in a fresh shell. Focused tsrf differed by 207 lines.

## Limits

Explicit orders independent of generated targets require separate post-distinct expansion. The focused replay supplies two independent indexes.
