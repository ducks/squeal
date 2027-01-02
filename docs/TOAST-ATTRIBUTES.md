# TOAST index descriptors

pg_attribute now describes both fixed-width chunk index keys, chunk_id
and chunk_seq. The extra catalog rows use the current logical index OID,
including after concurrent replacement. Physical TOAST data storage
remains open.

In nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal && python3 tests/attribute_layout.py && python3 tests/toast_indexes.py && make lint
```

All 59 catalog observations and 29 restart checks matched PostgreSQL 18.7.
Both WAL layouts matched the two key descriptors, including type, length
and nullability, across ordinary and concurrent rebuilds and restart.
