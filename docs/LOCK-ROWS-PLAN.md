# LockRows planning

Share the locking read validator between SELECT and EXPLAIN. LockRows plans use heap-backed paths and retain partial guard checks. Actual explicit transactions already retain the database mutex across locking reads.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in lock_rows_plan sql_cursors held_cursors lock_timeout partial_bitmap partial_index_only name_index_guards partial_index_scan partial_arbiter index_predicate_text btree_ordered_scan btree_dedup predicate_plans name_predicates
do
    python3 tests/$f.py || exit 1
done
bash scripts/focused-select.sh target/debug/squeal
make lint
```

All 23 comparisons matched per WAL layout. All 14 suites, lint, test_setup and int8 passed. The focused select replay differed by 13 lines in analyzed plans and filter order.

## Limits

Locking is database-wide. Only nonverbose cost-free plans on simple supported table reads are added. The focused replay uses independent index setup.
