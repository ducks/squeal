# Set argument diagnostics

Check prohibited set calls before binding conditional, aggregate, window, FROM and pagination contexts. Position diagnostics on the offending call and supply the PostgreSQL lateral hint for conditional and aggregate arguments.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in series_contexts explain_nested_series nested_series explain_project_set explain_series ordered_project_set explain_series_expressions series_expressions series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 16 diagnostic comparisons matched per WAL layout. All 19 suites, lint, test_setup, int8 and focused limit passed. Focused tsrf differed by 342 lines.

## Limits

The parser recognizes built-in set functions and does not descend into subqueries. User-defined set functions require catalog lookup. The focused replay supplies two independent indexes.
