# Concurrent unique index rebuilds

Unique index keys in Squeal are derived from stored rows. Reconstruct and
validate the key set before publishing the new identity. Verify duplicate
rejection, comments, index definitions, unrelated identities and restart.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/reindex_btree.py && python3 tests/brin_reindex.py && make lint
```

For both append and preallocated WAL, 39 B-tree and 26 BRIN observations
matched PostgreSQL 18.7. Lint passed. Primary keys use separate metadata
and remain unsupported here. This does not establish concurrent lock parity.
