# Ordering rows before set expansion

A single ORDER BY column from a base table can order the input before target functions run. Traverse a complete integer btree when possible, otherwise sort positions. Apply LIMIT and OFFSET to the expanded stream and stop before evaluating further rows.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in ordered_project_set series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])' > /tmp/sqinsert646.sh
sed 's/test_setup insert insert_conflict/test_setup int8 limit tsrf/' /tmp/sqinsert646.sh > /tmp/sqlimit903.sh
bash /tmp/sqlimit903.sh target/debug/squeal
make lint
```

All 18 comparisons matched per WAL layout. All 12 suites, lint, test_setup and int8 passed. Focused limit and tsrf differed by 121 and 515 lines.

## Limits

This path requires simple column projections and target functions, without DISTINCT or WITH TIES. Ordering on the expanded value uses the general materialized path.
