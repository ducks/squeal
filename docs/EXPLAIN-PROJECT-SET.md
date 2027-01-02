# Verbose ProjectSet plans

Render expanded outputs and sort placement from the selected ordered input, or standalone series above a Result node. Parent expressions reference the expanded target slots.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in explain_project_set explain_series ordered_project_set series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 14 comparisons matched per WAL layout. All 14 suites, lint, test_setup and int8 passed. Focused limit and tsrf differed by 85 and 515 lines.

## Limits

This covers verbose cost-free plans for direct series targets. The development replay creates two indexes separately to avoid replaying the full create_index script.
