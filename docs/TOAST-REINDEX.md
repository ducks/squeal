# System TOAST maintenance access

The catalog grants map now includes pg_toast with no public usage
by default. Granting usage allows relation lookup. A restricted actor
still receives a permission error on the specific table or index.
The checks cover built-in TOAST relations and do not implement
physical maintenance of PostgreSQL catalogs.

All 74 reindex checks and 41 invalid unique index observations per WAL
mode matched PostgreSQL 18.7. Lint passed. Run in nix-shell with
CARGO_INCREMENTAL=0 and CARGO_PROFILE_DEV_DEBUG=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/reindex_catalog.py && python3 tests/invalid_unique.py && make lint
```
