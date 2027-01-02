# Explicit null placement in simple SELECT

Use normal sort direction when its default agrees with NULLS FIRST or LAST.
For the opposite placement, bind a leading boolean null test on the resolved
column. This works for output aliases and ordinals and preserves secondary
sort keys and LIMIT. Nondefault placement on arbitrary expressions, grouped,
window, set operation and distinct queries remains unsupported.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/unique_order.py && python3 tests/btree_dedup.py && python3 tests/unique_attach.py && python3 tests/reindex_btree.py && make lint
```

PostgreSQL 18.7 matched 36 ordering, 27 grouping, 25 constraint attachment
and 39 reindex observations per WAL layout. Lint passed.
