# Session-local composite types

Qualified row types in pg_temp use the session catalog. Tests cover direct
casts, duplicate creation, visibility from another session, drop and rollback.
Persistent dependencies on private records remain unsupported.

`cargo fmt && cargo build --bin squeal && python3 tests/local_composites.py && python3 tests/temp_domains.py && make lint`
matched 22 observations per suite on each WAL layout.
Lint passed.
