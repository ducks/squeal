# Concurrent exclusion index requests

PostgreSQL 18.7 matched all ten exclusion observations per WAL mode
and 15 storage observations. The table-level warning leaves the
exclusion index OID unchanged. Overlapping ranges still fail after
rebuild and restart. Direct concurrent replacement returns 0A000.
The test covers a GiST exclusion on int4range.

Run in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/reindex_exclusion.py && python3 tests/reindex_storage.py && make lint
```
