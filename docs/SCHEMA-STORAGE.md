# Stable relation file identities

Storage-backed user relations report their initial object identifier
as relfilenode. Reindexing changes the affected index storage but leaves
its heap and the other schema alone. This is logical file metadata.
General heap rewrites and separate physical files are outside this slice.

PostgreSQL 18.7 matched 16 catalog checks, 74 checks per WAL mode on
reindexing and 16 temporary snapshot checks. The old local NULL
assertion now checks the original file identity against the relation
OID across restart. Run in nix-shell with CARGO_PROFILE_DEV_DEBUG=0
and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/catalog_oid_indexes.py && python3 tests/reindex_catalog.py && python3 tests/temp_snapshot.py && make lint
```
