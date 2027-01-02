# Series expressions

Bind series and unnest calls within scalar target arithmetic, comparisons and sort expressions to hidden output slots. Repeated immutable calls share a slot. SQL column lookup and star expansion continue to use the visible input columns.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in explain_project_set explain_series ordered_project_set series_expressions series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 17 comparisons matched per WAL layout. All 15 suites, lint, test_setup, int8 and focused limit passed. Focused tsrf differed by 450 lines.

## Limits

This rewrite excludes conditional and aggregate function arguments. Nested set expressions and grouped outputs require separate planning. The replay supplies two ordinary indexes independently.
