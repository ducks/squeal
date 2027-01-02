# Row membership

Bind row fields against the subquery output columns. A bounded tuple set supports exact matches and preserves null fields. If no exact match exists, a candidate with no definitely unequal fields makes IN or NOT IN unknown. Empty subqueries still produce a definite answer.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_leaf_scan table_union lateral_stars row_membership values_subqueries union lateral_values in_subqueries row_values values_joins values_cte constant_values float_values view_subqueries unique_order partition_conflict partition_checks partition_alter partition_tree inherited_columns
do
    python3 tests/$f.py || exit 1
done
python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])' > /tmp/sqinsert646.sh
sed 's/test_setup insert insert_conflict/test_setup int8 select/' /tmp/sqinsert646.sh > /tmp/sqselect840q.sh
bash /tmp/sqselect840q.sh target/debug/squeal
make lint
```

Verified on the 840 through 844 stack. All 20 suites and lint passed. The new suites matched 12 TABLE, 12 lateral star, 15 row membership, 10 scalar VALUES and 17 partition observations per WAL layout. Upstream test_setup and int8 passed. The focused select output still differed by 159 lines without the preceding create_index script.

## Limits

The existing membership type restrictions apply per field. A comparison work limit bounds scans for null-sensitive matches.
