# Parallel target series

Bind each generate_series target through the typed series planner. Expand series and unnest targets in lockstep after filtering and pad shorter sets with NULL.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in series_targets integer_series numeric_series series_widening timestamp_series zoned_series insert_series unnest_ordinality multirange_unnest lateral_stars lateral_values
do
    python3 tests/$f.py || exit 1
done
python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])' > /tmp/sqinsert646.sh
sed 's/test_setup insert insert_conflict/test_setup int8 limit tsrf/' /tmp/sqinsert646.sh > /tmp/sqlimit903.sh
bash /tmp/sqlimit903.sh target/debug/squeal
make lint
```

All 21 comparisons matched per WAL layout. All 11 suites, lint, test_setup and int8 passed. Focused limit and tsrf differed by 145 and 515 lines.

## Limits

Nested, grouped and windowed targets require additional planning. The expansion shares existing cardinality and memory limits.
