# Rendering FETCH views

Recover LIMIT and OFFSET expressions from stored views and render canonical FETCH FIRST for tie-aware row counts. Integer comparisons reference resolved attributes. Explicit integer casts and NULL operands paired with int4 literals retain their types.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in fetch_view fetch_ties expression_plans view_ddl view_queries at_local time_zones sql_cursors held_cursors lock_rows_plan union table_union unique_order
do
    python3 tests/$f.py || exit 1
done
python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])' > /tmp/sqinsert646.sh
sed 's/test_setup insert insert_conflict/test_setup int8 limit tsrf/' /tmp/sqinsert646.sh > /tmp/sqlimit903.sh
bash /tmp/sqlimit903.sh target/debug/squeal
make lint
```

All 33 comparisons matched per WAL layout. All 13 suites, lint, test_setup and int8 passed. Focused limit and tsrf differed by 178 and 597 lines. The five FETCH view descriptions matched.

## Limits

The supported view printer covers individual binary restrictions and selected expressions. General SQL deparsing remains outside this slice.
