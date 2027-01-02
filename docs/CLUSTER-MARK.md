# Clustering preference

ALTER TABLE CLUSTER ON selects one ordinary btree index for future
clustering. SET WITHOUT CLUSTER clears that choice. Changing the mark
leaves rows in place. The mark follows the indexed table through
concurrent index replacement and is removed when its index is dropped.
Physical CLUSTER and choosing non-btree indexes remain out of scope.

Validation in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal
python3 tests/cluster_marks.py && python3 tests/reindex_catalog.py && make lint
```

Each WAL layout matched PostgreSQL 18.7 on 19 observations including
rollback, rebuild, restart, clearing and drop/recreation. All 74 reindex
catalog observations matched in each layout. This covers the clustering
preference portion of create_index only.
