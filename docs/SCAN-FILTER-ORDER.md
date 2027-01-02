# Sequential scan restriction ordering

Evaluate simple, infallible literal comparisons with equality restrictions after other comparisons. Preserve input order within each group and avoid changing index condition selection.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in scan_filter_order btree_analyze brin_analyze bitmap_json analyze lock_rows_plan partial_bitmap partial_index_only name_index_guards partial_index_scan partial_arbiter index_predicate_text btree_ordered_scan btree_dedup predicate_plans name_predicates btree_in unique_order
do
    python3 tests/$f.py || exit 1
done
bash scripts/focused-select.sh target/debug/squeal
make lint
python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])' > /tmp/sqinsert646.sh
sed 's/test_setup insert insert_conflict/test_setup int8 create_index select/' /tmp/sqinsert646.sh > /tmp/sqselect840.sh
bash /tmp/sqselect840.sh target/debug/squeal
```

All 21 comparisons matched per WAL layout. All 18 suites and lint passed. Focused test_setup, int8 and select passed with independent index setup. The separate create_index replay started with test_setup and int8 passing and is pending at commit time.

## Limits

This does not establish general predicate cost ordering. Independent partial index setup is only focused evidence.
