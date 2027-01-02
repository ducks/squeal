# Index storage identities

Slice 859 exposes index generations in pg_class.relfilenode. Every ordinary index starts with its relation OID. A nonconcurrent rebuild allocates a new storage generation while retaining its logical relation identity. A concurrent replacement starts at the replacement OID. Partitioned tables and indexes have no storage and report zero.

The catalog persists index generations and validates uniqueness, live references and allocator bounds. All 15 observations matched PostgreSQL 18.7, including rollback, concurrent replacement, table rebuild and indexed counts. A Squeal restart preserved the identifiers and a subsequent DROP INDEX succeeded. The existing catalog OID checks also passed. These are Squeal storage identities. PostgreSQL heap files, filesystem lookups and recursive partition rebuilds remain outside this slice.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/reindex_storage.py
python3 tests/catalog_oid_indexes.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.

Lint passed. The initial unit run on the pre-896 base reported the
two integer group budget test failures addressed separately in
98bd78db. Rerun the suite with that correction included.
