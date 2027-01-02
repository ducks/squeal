# Index-ordered peer groups

When the index already supplies ORDER BY, retain the final requested sort key and continue streaming through its peers. Exclude any hidden sort columns from projected output.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in indexed_ties btree_ordered_scan partial_index_scan correlated_page correlated_scalars correlated_exists correlated_where scalar_order integer_series fetch_ties fetch_view
do
    python3 tests/$f.py || exit 1
done
python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])' > /tmp/sqinsert646.sh
sed 's/test_setup insert insert_conflict/test_setup int8 limit tsrf/' /tmp/sqinsert646.sh > /tmp/sqlimit903.sh
bash /tmp/sqlimit903.sh target/debug/squeal
make lint
```

All 22 comparisons matched per WAL layout. All 11 suites, lint, test_setup and int8 passed. Focused limit and tsrf still differed by 161 and 576 lines respectively.

## Limits

The streaming path retains existing memory and source limits. Unsorted input still uses the materialized boundary.
