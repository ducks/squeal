# System catalog reindex checks

Concurrent system rebuilds reject system tables, indexes and their TOAST
relations. Concurrent schema maintenance on pg_catalog warns and skips
the catalogs. A database name must match the current session.
Transaction checks precede the maintenance work.

PostgreSQL 18.7 matched all 34 catalog diagnostics and 23 invalid unique
index observations per WAL layout. These checks include SQLSTATE,
severity and message. General schema and database rebuilds are
still unsupported here. The schema permission check covers ownership
and inherited ownership, without pg_maintain delegation.

Run in nix-shell with CARGO_INCREMENTAL=0 and CARGO_PROFILE_DEV_DEBUG=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/reindex_catalog.py && python3 tests/invalid_unique.py && make lint
```
