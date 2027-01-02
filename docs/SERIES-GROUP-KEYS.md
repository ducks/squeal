# Group by set targets

Use the same private slots for target, grouping and ordering expressions. Positional or named aliases bind to projected values. Grouping consumes each expanded row, including duplicates and keys omitted from the final output.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in series_group_keys integer_function_targets series_contexts explain_nested_series nested_series explain_project_set explain_series ordered_project_set explain_series_expressions series_expressions series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 13 comparisons matched per WAL layout. All 21 suites, lint, test_setup, int8 and focused limit passed. Focused tsrf differed by 308 lines.

## Limits

This slice handles grouping when every expansion contributes to grouping keys. The focused replay supplies two independent indexes.
