# Partial bitmap rechecks

Recheck guaranteed restrictions alongside single bitmap index conditions. For a disjunction, prove each arm independently under any shared guard. Apply shared restrictions to heap rows even on exact bitmap pages. The full predicate is checked for lossy pages.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partial_bitmap bitmap_ops bitmap_json gin_array_bitmap partial_index_only name_index_guards partial_index_scan partial_arbiter index_predicate_text btree_ordered_scan btree_dedup predicate_plans name_predicates interval_btree btree_in
do
    python3 tests/$f.py || exit 1
done
bash scripts/focused-select.sh target/debug/squeal
make lint
```

All 34 comparisons matched per WAL layout. All 15 suites, lint, test_setup and int8 passed. Focused select differed by 24 lines in analyzed plans, locking plans and filter order.

## Limits

The extra union path requires two usable partial integer indexes. The focused replay uses independent index setup.
