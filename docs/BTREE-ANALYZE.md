# Analyzed btree scans

Accept explicit ANALYZE ON and optional boolean options in any supported order. Instrument the index position traversal and count actual matches and filter removals for the forward scan.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in btree_analyze brin_analyze bitmap_json analyze lock_rows_plan partial_bitmap partial_index_only name_index_guards partial_index_scan partial_arbiter index_predicate_text btree_ordered_scan btree_dedup predicate_plans name_predicates
do
    python3 tests/$f.py || exit 1
done
bash scripts/focused-select.sh target/debug/squeal
make lint
```

All 25 comparisons matched per WAL layout. All 15 suites, lint, test_setup and int8 passed. Focused select differed by two lines for the order of conditions in a sequential filter.

## Limits

Restrict this path to ordinary scans with simple column projections, no covering index, no limits and a single traversal. The focused replay uses independent index setup.
