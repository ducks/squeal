# Nested series

Expand nested series in two levels. Independent calls run in lockstep with the inner calls. Outer series consume each expanded input row and repeat the other values as needed.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in nested_series explain_project_set explain_series ordered_project_set explain_series_expressions series_expressions series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 17 comparisons matched per WAL layout. All 17 suites, lint, test_setup, int8 and focused limit passed. Focused tsrf differed by 384 lines.

## Limits

Supports one nesting boundary on direct targets without other sources or filters. Deeper nesting and nested sort expressions remain unsupported. The focused replay supplies two independent indexes.
