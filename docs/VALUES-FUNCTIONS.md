# Integer VALUES functions

Bind integer parameters and expression rows for SQL functions returning SETOF integer. Both FROM and target list calls evaluate rows in body order, honoring strict null inputs.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in values_functions table_union values_subqueries partition_leaf_scan lateral_stars row_membership distinct_routines routine_ddl routine_storage routine_discovery routine_integration
do
    python3 tests/$f.py || exit 1
done
python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])' > /tmp/sqinsert646.sh
sed 's/test_setup insert insert_conflict/test_setup int8 select/' /tmp/sqinsert646.sh > /tmp/sqselect840q.sh
bash /tmp/sqselect840q.sh target/debug/squeal
make lint
```

The 15 comparisons matched per WAL layout. All 11 suites, lint, test_setup and int8 passed. Upstream select still differed by 139 lines in the focused run without create_index.

## Limits

Only bounded integer VALUES bodies are supported by this path. The focused run omits the create_index prerequisite.
