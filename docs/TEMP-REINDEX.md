# Session-local index rebuilds

Slice 865 routes REINDEX TABLE and REINDEX INDEX to the owning temporary catalog. CONCURRENTLY still fails inside an explicit transaction. Outside one, temporary targets rebuild with ordinary semantics and retain their logical OIDs. Storage allocations advance the shared allocator.

All 25 PostgreSQL 18.7 observations matched for two private tables, ON COMMIT behavior, stable OIDs and changed storage identities, rollback and a pg_temp-qualified index. Schema-wide rebuilds are separate.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/temp_reindex.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.

Lint passed. The initial unit suite on 7fd292d7 reported an unrelated
assertion failure in pagination_preserves_schema_errors_and_resource_limits.
The baseline expects FETCH FIRST to fail after support was added.
