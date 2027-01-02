# FETCH FIRST and WITH TIES

Interpret FETCH FIRST and NEXT including the default single row count. Keep the tie option alongside the existing bound limit and offset, and extend both ordinary and set-operation result slices over peers equal on every visible sort key. The ordering and boundary are preserved for cursor navigation.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in fetch_ties sql_cursors held_cursors lock_rows_plan union table_union unique_order
do
    python3 tests/$f.py || exit 1
done
python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])' > /tmp/sqinsert646.sh
sed 's/test_setup insert insert_conflict/test_setup int8 limit tsrf/' /tmp/sqinsert646.sh > /tmp/sqlimit903.sh
bash /tmp/sqlimit903.sh target/debug/squeal
make lint
```

All 37 comparisons matched per WAL layout. Seven suites, lint, test_setup and int8 passed. Focused limit and tsrf still differed by 240 and 597 lines respectively.

## Limits

Locking options other than the existing FOR UPDATE path remain unsupported. View deparsing and more general set-returning projections are separate work.
