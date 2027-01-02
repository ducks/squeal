# Concurrent B-tree reindex by name

Rebuild the selected ordinary ordered index under the maintenance context.
Replace its catalog identity only after the rebuild succeeds. Other indexes
retain their identity and BRIN summary state. This uses Squeal's snapshot
publication model. PostgreSQL's multi-phase lock behavior and rebuilds of
constraint indexes remain outside this slice.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/reindex_btree.py && python3 tests/brin_reindex.py && make lint
```

For both append and preallocated WAL, 29 B-tree and 26 BRIN observations
matched PostgreSQL 18.7. Lint passed. These focused tests do not qualify
the upstream create_index script.
