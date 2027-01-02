# Name guards in partial indexes

Use the engine's bytewise name ordering for comparisons of name literals. A stronger equality or bound permits the partial path. Exact or weaker guards implied by index membership need no extra check on an ordinary index scan.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in name_index_guards partial_index_scan partial_arbiter index_predicate_text btree_ordered_scan btree_dedup predicate_plans name_predicates
do
    python3 tests/$f.py || exit 1
done
bash scripts/focused-select.sh target/debug/squeal
make lint
```

All 25 comparisons matched per WAL layout. All eight suites, lint, test_setup and int8 passed. The focused select replay differed by 70 lines starting at EXPLAIN ANALYZE.

## Limits

Bitmap rechecks and covering partial paths need separate handling. The focused replay uses independent CREATE INDEX setup in place of the full create_index prerequisite.
