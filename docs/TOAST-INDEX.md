# TOAST index identity

An eligible heap reserves a distinct logical chunk index alongside its
TOAST relation. pg_index exposes the two primary key attributes, and
pg_class tracks a new storage identity on ordinary rebuilds. Concurrent
rebuilds replace the index identity too. Startup assigns missing chunk
index identities once and rejects duplicate identifiers.

This is catalog and maintenance support. Physical out-of-line chunk
storage and direct scans of TOAST indexes remain outside this slice.

Validation in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal && python3 tests/toast_indexes.py && python3 tests/toast_catalog.py && python3 tests/reindex_catalog.py && RUST_MIN_STACK=8388608 cargo test engine::toast && make lint
```

Both WAL layouts matched PostgreSQL 18.7 for index name, method, key,
flags, replacement behavior and restart. All 29 TOAST catalog observations
and 74 reindex observations per tested layout matched. The focused Rust
migration and exhaustion checks passed.
