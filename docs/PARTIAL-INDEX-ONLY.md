# Partial index-only scans

Maintain the same integer directory for partial btrees as for complete btrees, including write-time reservations and directory reconstruction after recovery. For qualifying partial paths that return only the key, emit one copy per indexed tuple from group spans.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partial_index_only name_index_guards partial_index_scan partial_arbiter index_predicate_text btree_ordered_scan btree_dedup predicate_plans name_predicates interval_btree btree_in
do
    python3 tests/$f.py || exit 1
done
bash scripts/focused-select.sh target/debug/squeal
make lint
```

All 21 comparisons matched per WAL layout. All 11 suites, lint, test_setup and int8 passed. Focused select differed by 64 lines.

## Limits

An indexed NULL, a residual predicate or additional projected columns require heap access. The focused replay uses independent index setup.
